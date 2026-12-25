//! The organization's own settings and rules, roles inside Hallkeep and in its apps, who can open what,
//! and apps opened to others (ticket 14). As in [`crate::manage`], the transactions come first and the
//! queries after them.

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::{
    AccessId, Acting, Actor, AppId, AppRole, AppRoleChange, AppRow, Event, Failure, Given, Group,
    GroupChange, GroupId, Listed, Made, Member, MembershipId, MembershipRow, Mention, Method,
    Named, NewAppRole, Offer, OfferId, Once, OpenedApp, Opening, OpeningFilter,
    OrganizationFailure, OrganizationId, OrganizationRow, Organizations, Page, Permission,
    PersonId, Ref, Role, RoleId, Rules, RulesChange, RulesNow, Served, Settings, SettingsChange,
    Thing, Through, judge_opening, would_let_in,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result, Taken};
use crate::manage::{before, group_named, id_and_name, listed, mention, missing, rows_of};
use crate::scope::{InOrganization, Tx};

/// How many people or apps are read at once to look who can open what. Those who cannot are passed
/// over here and not in the query, which would be a second way to decide it.
const LOOKED_AT: i64 = 1000;

impl Organizations for Store {
    async fn settings(&self, by: &Acting) -> Result<Settings> {
        self.read(by, |mut tx| async move {
            let settings = tx.settings(None).await?;
            Ok((tx, settings))
        })
        .await
    }

    async fn change_settings(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &SettingsChange,
    ) -> Result<Settings> {
        let permission = Permission::ChangeOrganization;
        self.change(by, permission, |mut tx, _| async move {
            let was = tx.settings(version).await?;
            let (becomes, changes) = was.changed(change);
            if changes.is_empty() {
                return Ok((tx, was));
            }
            tx.save_settings(&becomes).await?;
            tx.record(by.actor(), &Event::OrganizationChanged { changes })
                .await?;
            let settings = tx.settings(None).await?;
            Ok((tx, settings))
        })
        .await
    }

    async fn sign_in_rules(&self, by: &Acting) -> Result<RulesNow> {
        self.read(by, |mut tx| async move {
            let rules = tx.rules(None).await?;
            Ok((tx, rules))
        })
        .await
    }

    async fn change_rules(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &RulesChange,
        now: OffsetDateTime,
    ) -> Result<RulesNow> {
        let permission = Permission::ChangeOrganization;
        self.take_away(by, permission, |mut tx, _| async move {
            let was = tx.rules(version).await?;
            let (rules, changes) = was.rules.changed(change)?;
            if changes.is_empty() {
                return Ok((tx, was));
            }
            let mut tx = tx.leaves_someone_in(by, &rules, now).await?;
            tx.save_rules(&rules).await?;
            tx.record(by.actor(), &Event::SignInRulesChanged { changes })
                .await?;
            let rules = tx.rules(None).await?;
            Ok((tx, rules))
        })
        .await
    }

    async fn change_group(
        &self,
        by: &Acting,
        group: &Ref<GroupId>,
        version: Option<i64>,
        change: &GroupChange,
    ) -> Result<Group> {
        self.change(by, Permission::ManageGroups, |mut tx, _| async move {
            let was = tx.group(group).await?;
            expected(version, was.version)?;
            let (becomes, changes) = was.changed(change);
            if changes.is_empty() {
                return Ok((tx, was));
            }
            tx.save_group(&becomes).await?;
            let group = group_named(&becomes);
            tx.record(by.actor(), &Event::GroupChanged { group, changes })
                .await?;
            let group = tx.group(&Ref::Id(was.id)).await?;
            Ok((tx, group))
        })
        .await
    }

    async fn give_role(&self, by: &Acting, to: MembershipId, role: Role) -> Result<Member> {
        self.change(by, Permission::ManagePeople, |mut tx, judged| async move {
            tx.person_now(to).await?;
            tx.give_role(&judged, by, to, role).await?;
            let person = tx.person_here(to).await?;
            Ok((tx, person))
        })
        .await
    }

    async fn take_role(&self, by: &Acting, from: MembershipId, role: Role) -> Result<Member> {
        self.take_away(by, Permission::ManagePeople, |mut tx, taking| async move {
            tx.person_now(from).await?;
            tx.take_role(&taking, by, from, role).await?;
            let person = tx.person_here(from).await?;
            Ok((tx, person))
        })
        .await
    }

    async fn app_roles(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        page: Page<RoleId>,
    ) -> Result<Listed<AppRole>> {
        self.read(by, |mut tx| async move {
            let app = tx.app_here(app).await?.name.id;
            let roles = tx.app_roles(app, page).await?;
            Ok((tx, roles))
        })
        .await
    }

    async fn app_role(&self, by: &Acting, app: &Ref<AppId>, role: &Ref<RoleId>) -> Result<AppRole> {
        self.read(by, |mut tx| async move {
            let app = tx.app_here(app).await?.name.id;
            let role = tx.app_role(app, role).await?;
            Ok((tx, role))
        })
        .await
    }

    async fn add_app_role(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        new: &NewAppRole,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<AppRole>> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.own_app(app).await?;
            let id = RoleId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let role = tx.app_role(app.id, &Ref::Id(RoleId::from_uuid(id))).await;
                return Ok((tx, before(role)?));
            }
            tx.create_app_role(app.id, id, new).await?;
            let role = tx.app_role(app.id, &Ref::Id(id)).await?;
            let event = Event::AppRoleAdded {
                app,
                role: role.name.clone(),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, Made::Now(role)))
        })
        .await
    }

    async fn change_app_role(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        role: &Ref<RoleId>,
        version: Option<i64>,
        change: &AppRoleChange,
    ) -> Result<AppRole> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.own_app(app).await?;
            let was = tx.app_role(app.id, role).await?;
            expected(version, was.version)?;
            let (becomes, changes) = was.changed(change);
            if changes.is_empty() {
                return Ok((tx, was));
            }
            tx.save_app_role(&becomes).await?;
            let id = app.id;
            let event = Event::AppRoleChanged {
                app,
                role: becomes.name,
                changes,
            };
            tx.record(by.actor(), &event).await?;
            let role = tx.app_role(id, &Ref::Id(was.id)).await?;
            Ok((tx, role))
        })
        .await
    }

    async fn remove_app_role(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        role: &Ref<RoleId>,
        version: Option<i64>,
    ) -> Result<AppRole> {
        self.take_away(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.own_app(app).await?;
            let role = tx.app_role(app.id, role).await?;
            expected(version, role.version)?;
            let others = tx.others_served(app.id).await?;
            let id = app.id;
            let event = Event::AppRoleRemoved {
                app,
                role: role.name.clone(),
            };
            tx.record(by.actor(), &event).await?;
            // The access that was given with it there goes as well.
            for (there, _) in others {
                tx = tx.record_there(there, &event).await?;
            }
            tx.delete_app_role(id, role.id).await?;
            Ok((tx, role))
        })
        .await
    }

    async fn app_here(&self, by: &Acting, app: &Ref<AppId>) -> Result<Mention<AppId>> {
        self.read(by, |mut tx| async move {
            let app = tx.app_here(app).await?.name;
            Ok((tx, app))
        })
        .await
    }

    async fn who_can_open(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        filter: &OpeningFilter,
        page: Page<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<Listed<Opening<Named<MembershipId>>>> {
        self.read(by, |mut tx| async move {
            let app = tx.app_here(app).await?;
            let shown = tx.as_shown().await?;
            let mut found = Found::new(filter, page.limit);
            let mut after = page.after;
            while !found.is_full() {
                let rows = tx.people_and_grants(app.name.id, filter, after).await?;
                let Some(last) = rows.last() else { break };
                after = Some(last.0.id);
                let ended = rows.len() < usize::try_from(LOOKED_AT).unwrap_or_default();
                for (who, ended_at, grants) in rows {
                    let member = shown.member(who.id, ended_at, &grants);
                    let opens = judge_opening(app.clone(), member, now);
                    found.look_at(who, opens, grants);
                }
                if ended {
                    break;
                }
            }
            Ok((tx, found.listed()))
        })
        .await
    }

    async fn what_opens(
        &self,
        by: &Acting,
        person: MembershipId,
        filter: &OpeningFilter,
        page: Page<AppId>,
        now: OffsetDateTime,
    ) -> Result<Listed<Opening<Mention<AppId>>>> {
        self.read(by, |mut tx| async move {
            let ended_at = tx.person_here(person).await?.ended_at;
            let shown = tx.as_shown().await?;
            let mut found = Found::new(filter, page.limit);
            let mut after = page.after;
            while !found.is_full() {
                let rows = tx.apps_and_grants(person, filter, after).await?;
                let Some(last) = rows.last() else { break };
                after = Some(last.0.name.id);
                let ended = rows.len() < usize::try_from(LOOKED_AT).unwrap_or_default();
                for (app, grants) in rows {
                    let member = shown.member(person, ended_at, &grants);
                    let name = app.name.clone();
                    let opens = judge_opening(app, member, now);
                    found.look_at(name, opens, grants);
                }
                if ended {
                    break;
                }
            }
            Ok((tx, found.listed()))
        })
        .await
    }

    async fn served(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        page: Page<OrganizationId>,
    ) -> Result<Listed<Served>> {
        self.read(by, |mut tx| async move {
            let app = tx.own_app(app).await?;
            let served = tx.served(app.id, page).await?;
            Ok((tx, served))
        })
        .await
    }

    async fn offer_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        to: OrganizationId,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<Offer>> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.own_app(app).await?;
            let id = OfferId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let offer = tx.own_offer(OfferId::from_uuid(id)).await;
                return Ok((tx, before(offer)?));
            }
            match tx.served_one(app.id, to).await? {
                Some(served) if served.open => {
                    return Err(OrganizationFailure::AlreadyOpen.into());
                }
                Some(_) => return Err(OrganizationFailure::AlreadyOffered.into()),
                None => {}
            }
            tx.create_offer(id, &app, to).await?;
            let to = known_by_id(to);
            tx.record(by.actor(), &Event::AppOffered { app, to })
                .await?;
            let offer = tx.own_offer(id).await?;
            Ok((tx, Made::Now(offer)))
        })
        .await
    }

    async fn close_app(&self, by: &Acting, app: &Ref<AppId>, to: OrganizationId) -> Result<Served> {
        self.take_away(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.own_app(app).await?;
            // The offer first. Whoever accepts it at this moment has opened the app by the time that
            // this goes on, and then it is closed as well.
            let offered = tx.served_one(app.id, to).await?;
            tx.withdraw(app.id, to).await?;
            let served = tx.served_one(app.id, to).await?;
            let is_open = served.is_some();
            let served = served
                .or(offered)
                .ok_or(OrganizationFailure::NotOpenThere)?;
            tx.tell_before_removal(app.id, Some(to)).await?;
            tx.close(app.id, to).await?;
            let event = Event::AppClosedTo {
                app,
                organization: called(&served),
            };
            tx.record(by.actor(), &event).await?;
            if is_open && to != by.organization() {
                tx = tx.record_there(to, &event).await?;
            }
            Ok((tx, served))
        })
        .await
    }

    async fn offers(&self, by: &Acting, page: Page<OfferId>) -> Result<Listed<Offer>> {
        self.read(by, |mut tx| async move {
            let offers = tx.offers(page).await?;
            Ok((tx, offers))
        })
        .await
    }

    async fn accept_offer(&self, by: &Acting, offer: OfferId) -> Result<OpenedApp> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let offer = tx.offer(offer).await?;
            tx.accept(&offer).await?;
            let app = offer.app;
            let mut tx = tx.answered(by, offer, true).await?;
            let app = tx.opened_app(app).await?;
            Ok((tx, app))
        })
        .await
    }

    async fn refuse_offer(&self, by: &Acting, offer: OfferId) -> Result<Offer> {
        self.take_away(by, Permission::ManageApps, |mut tx, _| async move {
            let offer = tx.offer(offer).await?;
            tx.take_out(&offer).await?;
            let told = offer.offer.clone();
            let tx = tx.answered(by, offer, false).await?;
            Ok((tx, told))
        })
        .await
    }

    async fn opened_apps(&self, by: &Acting, page: Page<AppId>) -> Result<Listed<OpenedApp>> {
        self.read(by, |mut tx| async move {
            let apps = tx.opened_apps(page).await?;
            Ok((tx, apps))
        })
        .await
    }

    async fn give_up_app(&self, by: &Acting, app: AppId) -> Result<OpenedApp> {
        self.take_away(by, Permission::ManageApps, |mut tx, _| async move {
            let here = tx.app_here(&Ref::Id(app)).await?;
            if here.owner == by.organization() {
                return Err(missing(Thing::App));
            }
            let opened = tx.opened_app(app).await?;
            tx.tell_before_removal(app, Some(by.organization())).await?;
            tx.close(app, by.organization()).await?;
            let event = Event::AppClosedTo {
                app: here.name,
                organization: tx.settings(None).await?.organization,
            };
            tx.record(by.actor(), &event).await?;
            let tx = tx.record_there(here.owner, &event).await?;
            Ok((tx, opened))
        })
        .await
    }
}

/// Refuses a change that was made for an earlier version. Nobody else changes anything in the
/// organization until this one is done.
fn expected(version: Option<i64>, is: i64) -> Result<()> {
    match version {
        Some(version) if version != is => Err(Failure::VersionOld(is).into()),
        _ => Ok(()),
    }
}

/// An organization of which nothing is known here but its id.
fn known_by_id(id: OrganizationId) -> Mention<OrganizationId> {
    Mention {
        id,
        name: id.to_string(),
        title: id.to_string(),
    }
}

/// What it is called in the log of the one whose app it was open to.
fn called(served: &Served) -> Mention<OrganizationId> {
    let id = served.organization;
    match &served.called {
        Some((name, title)) => Mention {
            id,
            name: name.clone(),
            title: title.clone(),
        },
        None => known_by_id(id),
    }
}

/// An offer with whom it comes from, which the organization that it is made to is not told.
struct Offered {
    owner: OrganizationId,
    app: AppId,
    offer: Offer,
}

/// Those whom a list shows, out of all that were looked at.
struct Found<'a, W> {
    filter: &'a OpeningFilter,
    limit: usize,
    items: Vec<Opening<W>>,
}

impl<'a, W> Found<'a, W> {
    fn new(filter: &'a OpeningFilter, limit: u16) -> Self {
        Self {
            filter,
            limit: limit.into(),
            items: Vec::new(),
        }
    }

    /// With one more than the page holds, which shows that there are others.
    fn is_full(&self) -> bool {
        self.items.len() > self.limit
    }

    fn look_at(
        &mut self,
        what: W,
        opens: Result<BTreeSet<String>, hallkeep_core::Reason>,
        grants: Vec<Given>,
    ) {
        let wanted = self
            .filter
            .opens
            .is_none_or(|wanted| wanted == opens.is_ok());
        if wanted && !self.is_full() {
            self.items.push(Opening {
                what,
                opens,
                grants,
            });
        }
    }

    fn listed(mut self) -> Listed<Opening<W>> {
        let more = self.is_full();
        self.items.truncate(self.limit);
        Listed {
            items: self.items,
            more,
        }
    }
}

/// The organization as its own people see it, which is a part of what the decision looks at.
struct Shown {
    organization: OrganizationId,
    row: OrganizationRow,
}

impl Shown {
    fn member(
        &self,
        id: MembershipId,
        ended_at: Option<OffsetDateTime>,
        grants: &[Given],
    ) -> MembershipRow {
        MembershipRow {
            id,
            organization: self.organization,
            ended_at,
            shown: Some(self.row.clone()),
            // What they may do here and which groups they are in changes nothing about an app.
            inside: Vec::new(),
            groups: BTreeSet::new(),
            access: grants.iter().map(|given| given.role.clone()).collect(),
        }
    }
}

fn read_role(row: &PgRow) -> Result<AppRole> {
    Ok(AppRole {
        id: RoleId::from_uuid(row.try_get("id")?),
        name: row.try_get("name")?,
        title: row.try_get("title")?,
        version: row.try_get("version")?,
        grants: row.try_get("grants")?,
        created_at: row.try_get("created_at")?,
    })
}

/// $1 is the organization, and $2 the app.
macro_rules! select_roles {
    ($rest:literal) => {
        concat!(
            "SELECT r.id, r.key::text AS name, r.title::text, r.version, r.created_at,
                (SELECT count(*) FROM access a
                    WHERE a.organization_id = $1 AND a.app_id = $2 AND a.role_id = r.id) AS grants
            FROM roles r WHERE r.app_id = $2 ",
            $rest
        )
    };
}

fn read_served(row: &PgRow) -> Result<Served> {
    let name: Option<String> = row.try_get("name")?;
    Ok(Served {
        organization: OrganizationId::from_uuid(row.try_get("id")?),
        called: name.zip(row.try_get("title")?),
        open: row.try_get("open")?,
        since: row.try_get("since")?,
    })
}

/// $1 is the organization, and $2 its app. Its own name it knows, and that of another only from when
/// that one said yes.
macro_rules! select_served {
    ($rest:literal) => {
        concat!(
            "SELECT s.id, coalesce(s.name, o.name)::text AS name,
                coalesce(s.title, o.title)::text AS title, s.open, s.since
            FROM (
                SELECT served_organization_id AS id, served_name AS name, served_title AS title,
                    true AS open, created_at AS since
                FROM app_organizations WHERE organization_id = $1 AND app_id = $2
                UNION ALL
                SELECT f.served_organization_id, NULL, NULL, false, f.created_at
                FROM app_offers f WHERE f.organization_id = $1 AND f.app_id = $2
                    AND NOT EXISTS (SELECT FROM app_organizations a
                        WHERE a.organization_id = $1 AND a.app_id = $2
                            AND a.served_organization_id = f.served_organization_id)
            ) s LEFT JOIN organizations o ON o.id = s.id AND o.id = $1 ",
            $rest
        )
    };
}

fn read_offer(row: &PgRow) -> Result<Offer> {
    Ok(Offer {
        id: OfferId::from_uuid(row.try_get("id")?),
        app: AppId::from_uuid(row.try_get("app_id")?),
        app_title: row.try_get("app_title")?,
        owner_title: row.try_get("organization_title")?,
        to: OrganizationId::from_uuid(row.try_get("served_organization_id")?),
        created_at: row.try_get("created_at")?,
    })
}

/// $1 is an organization, on either side of the offer.
macro_rules! select_offers {
    ($rest:literal) => {
        concat!(
            "SELECT id, organization_id, app_id, served_organization_id, app_title::text,
                organization_title::text, created_at
            FROM app_offers ",
            $rest
        )
    };
}

fn read_opened(row: &PgRow) -> Result<OpenedApp> {
    Ok(OpenedApp {
        app: mention(row, ["id", "name", "title"], AppId::from_uuid)?,
        owner_title: row.try_get("owner_title")?,
        enabled: row.try_get("enabled")?,
        since: row.try_get("since")?,
    })
}

/// $1 is the organization that they are open to.
macro_rules! select_opened {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.name::text, a.title::text, a.disabled_at IS NULL AS enabled,
                s.owner_title::text, s.created_at AS since
            FROM app_organizations s JOIN apps a ON a.id = s.app_id
            WHERE s.served_organization_id = $1 ",
            $rest
        )
    };
}

/// The settings and the rules.
impl Tx<InOrganization> {
    pub(crate) async fn settings(&mut self, version: Option<i64>) -> Result<Settings> {
        let row = sqlx::query(
            "SELECT id, name::text, title::text, audit_retention_days, version, created_at
            FROM organizations WHERE id = $1",
        )
        .bind(self.organization())
        .fetch_one(self.connection())
        .await?;
        let days: i32 = row.try_get("audit_retention_days")?;
        let settings = Settings {
            organization: mention(&row, ["id", "name", "title"], OrganizationId::from_uuid)?,
            audit_kept_days: u16::try_from(days).unwrap_or(u16::MAX),
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
        };
        expected(version, settings.version)?;
        Ok(settings)
    }

    async fn save_settings(&mut self, settings: &Settings) -> Result<()> {
        // On its own, because an update that names it, changed or not, waits for everything that is
        // being written about the organization.
        sqlx::query("UPDATE organizations SET name = $2 WHERE id = $1 AND name <> $2")
            .bind(self.organization())
            .bind(&settings.organization.name)
            .execute(self.connection())
            .await
            .map_err(of_organization)?;
        sqlx::query(
            "UPDATE organizations SET title = $2, audit_retention_days = $3, version = version + 1
            WHERE id = $1",
        )
        .bind(self.organization())
        .bind(&settings.organization.title)
        .bind(i32::from(settings.audit_kept_days))
        .execute(self.connection())
        .await
        .map_err(of_organization)?;
        Ok(())
    }

    async fn rules(&mut self, version: Option<i64>) -> Result<RulesNow> {
        let row = sqlx::query("SELECT rules, version FROM organizations WHERE id = $1")
            .bind(self.organization())
            .fetch_one(self.connection())
            .await?;
        let stored: Value = row.try_get("rules")?;
        let now = RulesNow {
            rules: Rules::read(&stored),
            version: row.try_get("version")?,
        };
        expected(version, now.version)?;
        Ok(now)
    }

    async fn save_rules(&mut self, rules: &Rules) -> Result<()> {
        sqlx::query("UPDATE organizations SET rules = $2, version = version + 1 WHERE id = $1")
            .bind(self.organization())
            .bind(Json(rules))
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Refuses rules that would shut out the person who makes them, or every owner. What someone has
    /// to sign in with is theirs and shows in nothing but this.
    async fn leaves_someone_in(
        mut self,
        by: &Acting,
        rules: &Rules,
        now: OffsetDateTime,
    ) -> Result<Self> {
        if let Through::Session { person, session } = by.through() {
            let mut own = self.as_person(person).await?;
            let row = own.session_row(session).await?;
            self = own.in_organization(by.organization()).await?;
            let row = row.ok_or(hallkeep_core::NotAllowed::Permission)?;
            would_let_in(&row, by.organization(), rules, now)
                .map_err(OrganizationFailure::RulesShutOutMaker)?;
            if by.role() == Role::Owner {
                return Ok(self);
            }
        }
        let owners = self.owners(None).await?;
        for owner in &owners {
            if self.has_means(*owner, rules).await? {
                return Ok(self);
            }
        }
        // Without any owner there is none to shut out.
        if owners.is_empty() {
            Ok(self)
        } else {
            Err(OrganizationFailure::RulesShutOutOwners.into())
        }
    }

    /// Whether someone has what it takes to sign in by these rules: a passkey, or a password or an
    /// address of theirs, with a second step where one is asked for. An outside login is the
    /// organization's, and there is none yet (ticket 44).
    async fn has_means(&mut self, person: PersonId, rules: &Rules) -> Result<bool> {
        let question = sqlx::query_scalar(
            "SELECT ($2 AND EXISTS (SELECT FROM passkeys WHERE person_id = $1))
                OR ((NOT $5 OR EXISTS (SELECT FROM second_steps WHERE person_id = $1
                        AND kind = 'totp' AND confirmed_at IS NOT NULL))
                    AND (($3 AND EXISTS (SELECT FROM passwords WHERE person_id = $1))
                        OR ($4 AND EXISTS (SELECT FROM person_emails WHERE person_id = $1
                            AND verified_at IS NOT NULL))))",
        );
        let may = |method| rules.methods.contains(&method);
        let question = question
            .bind(person.as_uuid())
            .bind(may(Method::Passkey))
            .bind(may(Method::Password))
            .bind(may(Method::EmailCode))
            .bind(rules.second_step);
        self.ask_as(person, question).await
    }
}

/// What can go wrong when an organization itself is changed.
fn of_organization(error: sqlx::Error) -> Error {
    match error.into() {
        Error::Taken(Taken::Name) => OrganizationFailure::NameTaken.into(),
        Error::Invalid { rule } if rule == "rules_can_be_met" => {
            OrganizationFailure::RulesFirst.into()
        }
        other => other,
    }
}

/// The roles in an app.
impl Tx<InOrganization> {
    /// An app that belongs to the organization, as others mention it.
    async fn own_app(&mut self, app: &Ref<AppId>) -> Result<Mention<AppId>> {
        let (id, name) = id_and_name(app, AppId::as_uuid);
        let row = sqlx::query(
            "SELECT id, name::text, title::text FROM apps
            WHERE organization_id = $1 AND (id = $2 OR name = $3)",
        )
        .bind(self.organization())
        .bind(id)
        .bind(name)
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(missing(Thing::App))?;
        mention(&row, ["id", "name", "title"], AppId::from_uuid)
    }

    async fn app_roles(&mut self, app: AppId, page: Page<RoleId>) -> Result<Listed<AppRole>> {
        let rows = sqlx::query(select_roles!(
            "AND ($3::uuid IS NULL OR r.id > $3) ORDER BY r.id LIMIT $4"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(page.after.map(RoleId::as_uuid))
        .bind(rows_of(page))
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read_role)
    }

    pub(crate) async fn app_role(&mut self, app: AppId, role: &Ref<RoleId>) -> Result<AppRole> {
        let (id, name) = id_and_name(role, RoleId::as_uuid);
        let row = sqlx::query(select_roles!("AND (r.id = $3 OR r.key = $4)"))
            .bind(self.organization())
            .bind(app.as_uuid())
            .bind(id)
            .bind(name)
            .fetch_optional(self.connection())
            .await?;
        read_role(&row.ok_or(missing(Thing::Role))?)
    }

    async fn create_app_role(&mut self, app: AppId, id: RoleId, new: &NewAppRole) -> Result<()> {
        sqlx::query(
            "INSERT INTO roles (organization_id, app_id, id, key, title)
            VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id.as_uuid())
        .bind(&new.name)
        .bind(&new.title)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn save_app_role(&mut self, role: &AppRole) -> Result<()> {
        sqlx::query(
            "UPDATE roles SET key = $3, title = $4, version = version + 1
            WHERE organization_id = $1 AND id = $2 AND app_id IS NOT NULL",
        )
        .bind(self.organization())
        .bind(role.id.as_uuid())
        .bind(&role.name)
        .bind(&role.title)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The access that was given with it goes too, wherever that was.
    async fn delete_app_role(&mut self, app: AppId, id: RoleId) -> Result<()> {
        sqlx::query("DELETE FROM roles WHERE organization_id = $1 AND app_id = $2 AND id = $3")
            .bind(self.organization())
            .bind(app.as_uuid())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(())
    }
}

/// Who can open what.
impl Tx<InOrganization> {
    async fn as_shown(&mut self) -> Result<Shown> {
        let title = self.settings(None).await?.organization.title;
        let rules = self.rules(None).await?.rules;
        Ok(Shown {
            organization: OrganizationId::from_uuid(self.organization()),
            row: OrganizationRow { title, rules },
        })
    }

    async fn people_and_grants(
        &mut self,
        app: AppId,
        filter: &OpeningFilter,
        after: Option<MembershipId>,
    ) -> Result<Vec<(Named<MembershipId>, Option<OffsetDateTime>, Vec<Given>)>> {
        let rows = sqlx::query(
            "SELECT m.id, m.name::text, m.ended_at FROM memberships m
            WHERE m.organization_id = $1 AND ($2::uuid IS NULL OR m.id > $2)
                AND ($3 OR m.ended_at IS NULL)
                AND NOT EXISTS (SELECT FROM unnest($4::text[]) word
                    WHERE strpos(lower(m.name || ' ' || m.address), lower(word)) = 0)
            ORDER BY m.id LIMIT $5",
        )
        .bind(self.organization())
        .bind(after.map(MembershipId::as_uuid))
        .bind(filter.ended)
        .bind(filter.search.as_ref().map(|words| &words.0))
        .bind(LOOKED_AT)
        .fetch_all(self.connection())
        .await?;
        let ids: Vec<Uuid> = rows
            .iter()
            .map(|row| row.try_get("id"))
            .collect::<Result<_, _>>()?;
        let mut grants = self.grants_of(&ids, &[app.as_uuid()]).await?;
        let read = |row: &PgRow| {
            let id = row.try_get("id")?;
            let who = Named {
                id: MembershipId::from_uuid(id),
                name: row.try_get("name")?,
            };
            let grants = grants.remove(&(id, app.as_uuid())).unwrap_or_default();
            Ok((who, row.try_get("ended_at")?, grants))
        };
        rows.iter().map(read).collect()
    }

    /// Its own apps and those of others that are open to it.
    async fn apps_and_grants(
        &mut self,
        person: MembershipId,
        filter: &OpeningFilter,
        after: Option<AppId>,
    ) -> Result<Vec<(AppRow, Vec<Given>)>> {
        let rows = sqlx::query(
            "SELECT p.id, p.name::text, p.title::text, p.disabled_at, p.organization_id AS owner,
                s.app_id IS NOT NULL AS open
            FROM apps p LEFT JOIN app_organizations s
                ON s.app_id = p.id AND s.served_organization_id = $1
            WHERE (p.organization_id = $1 OR s.app_id IS NOT NULL)
                AND ($2::uuid IS NULL OR p.id > $2)
                AND NOT EXISTS (SELECT FROM unnest($3::text[]) word
                    WHERE strpos(lower(p.name || ' ' || p.title), lower(word)) = 0)
            ORDER BY p.id LIMIT $4",
        )
        .bind(self.organization())
        .bind(after.map(AppId::as_uuid))
        .bind(filter.search.as_ref().map(|words| &words.0))
        .bind(LOOKED_AT)
        .fetch_all(self.connection())
        .await?;
        let ids: Vec<Uuid> = rows
            .iter()
            .map(|row| row.try_get("id"))
            .collect::<Result<_, _>>()?;
        let person = person.as_uuid();
        let mut grants = self.grants_of(&[person], &ids).await?;
        let read = |row: &PgRow| {
            let app = self.read_here(row)?;
            let grants = grants.remove(&(person, app.name.id.as_uuid()));
            Ok((app, grants.unwrap_or_default()))
        };
        rows.iter().map(read).collect()
    }

    /// What was given of these apps to these people, by who and which app. Asked once for all of them:
    /// asked for each person in turn, a page of 5000 people took longer than a list may take.
    async fn grants_of(
        &mut self,
        people: &[Uuid],
        apps: &[Uuid],
    ) -> Result<HashMap<(Uuid, Uuid), Vec<Given>>> {
        let rows = sqlx::query(
            "SELECT g.*, r.key::text AS role FROM (
                SELECT a.membership_id AS person, a.app_id, a.id, a.role_id, NULL::uuid AS group_id,
                    NULL AS group_name, NULL AS group_title
                FROM access a WHERE a.organization_id = $1 AND a.membership_id = ANY ($2)
                    AND a.app_id = ANY ($3)
                UNION ALL
                SELECT i.membership_id, a.app_id, a.id, a.role_id, h.id, h.name::text, h.title::text
                FROM group_members i
                JOIN access a ON a.organization_id = $1 AND a.group_id = i.group_id
                    AND a.app_id = ANY ($3)
                JOIN groups h ON h.organization_id = $1 AND h.id = i.group_id
                WHERE i.organization_id = $1 AND i.membership_id = ANY ($2)
            ) g LEFT JOIN roles r ON r.id = g.role_id ORDER BY g.id",
        )
        .bind(self.organization())
        .bind(people)
        .bind(apps)
        .fetch_all(self.connection())
        .await?;
        let mut grants: HashMap<_, Vec<Given>> = HashMap::new();
        for row in &rows {
            let group: Option<Uuid> = row.try_get("group_id")?;
            let group = match group {
                Some(_) => Some(mention(
                    row,
                    ["group_id", "group_name", "group_title"],
                    GroupId::from_uuid,
                )?),
                None => None,
            };
            let to = (row.try_get("person")?, row.try_get("app_id")?);
            grants.entry(to).or_default().push(Given {
                id: AccessId::from_uuid(row.try_get("id")?),
                group,
                role: row.try_get("role")?,
            });
        }
        Ok(grants)
    }
}

/// Apps that are open to other organizations, from the side that owns them.
impl Tx<InOrganization> {
    async fn served(&mut self, app: AppId, page: Page<OrganizationId>) -> Result<Listed<Served>> {
        let rows = sqlx::query(select_served!(
            "WHERE $3::uuid IS NULL OR s.id > $3 ORDER BY s.id LIMIT $4"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(page.after.map(OrganizationId::as_uuid))
        .bind(rows_of(page))
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read_served)
    }

    async fn served_one(&mut self, app: AppId, to: OrganizationId) -> Result<Option<Served>> {
        let row = sqlx::query(select_served!("WHERE s.id = $3"))
            .bind(self.organization())
            .bind(app.as_uuid())
            .bind(to.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        row.as_ref().map(read_served).transpose()
    }

    /// The other organizations that an app is open to, with what they are called here.
    pub(crate) async fn others_served(
        &mut self,
        app: AppId,
    ) -> Result<Vec<(OrganizationId, Mention<OrganizationId>)>> {
        let rows = sqlx::query(select_served!("WHERE s.open AND s.id <> $1 ORDER BY s.id"))
            .bind(self.organization())
            .bind(app.as_uuid())
            .fetch_all(self.connection())
            .await?;
        let read = |row| {
            let served = read_served(row)?;
            Ok((served.organization, called(&served)))
        };
        rows.iter().map(read).collect()
    }

    async fn create_offer(
        &mut self,
        id: OfferId,
        app: &Mention<AppId>,
        to: OrganizationId,
    ) -> Result<()> {
        let made = sqlx::query(
            "INSERT INTO app_offers (organization_id, id, app_id, served_organization_id, app_title,
                organization_title)
            SELECT id, $2, $3, $4, $5, title FROM organizations WHERE id = $1",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(app.id.as_uuid())
        .bind(to.as_uuid())
        .bind(&app.title)
        .execute(self.connection())
        .await;
        match made.map_err(Error::from) {
            // The app is there: nobody else changes anything here meanwhile.
            Err(Error::Reference) => Err(OrganizationFailure::NobodyToOffer.into()),
            made => made.map(drop),
        }
    }

    async fn own_offer(&mut self, id: OfferId) -> Result<Offer> {
        let row = sqlx::query(select_offers!("WHERE organization_id = $1 AND id = $2"))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        read_offer(&row.ok_or(missing(Thing::Offer))?)
    }

    async fn withdraw(&mut self, app: AppId, to: OrganizationId) -> Result<()> {
        sqlx::query(
            "DELETE FROM app_offers
            WHERE organization_id = $1 AND app_id = $2 AND served_organization_id = $3",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(to.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Closes an app to an organization, of which this has to be one of the two. The access and the
    /// sign-ins there go with it.
    async fn close(&mut self, app: AppId, to: OrganizationId) -> Result<()> {
        sqlx::query(
            "DELETE FROM app_organizations WHERE app_id = $2 AND served_organization_id = $3
                AND $1 IN (organization_id, served_organization_id)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(to.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// The same from the side that they are open to.
impl Tx<InOrganization> {
    async fn offers(&mut self, page: Page<OfferId>) -> Result<Listed<Offer>> {
        let rows = sqlx::query(select_offers!(
            "WHERE served_organization_id = $1 AND ($2::uuid IS NULL OR id > $2)
            ORDER BY id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(OfferId::as_uuid))
        .bind(rows_of(page))
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read_offer)
    }

    async fn offer(&mut self, id: OfferId) -> Result<Offered> {
        let row = sqlx::query(select_offers!(
            "WHERE served_organization_id = $1 AND id = $2"
        ))
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(missing(Thing::Offer))?;
        let offer = read_offer(&row)?;
        Ok(Offered {
            owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
            app: offer.app,
            offer,
        })
    }

    async fn accept(&mut self, offered: &Offered) -> Result<()> {
        let opened = sqlx::query(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id,
                owner_title, served_name, served_title)
            SELECT $2, $3, id, $4, name, title FROM organizations WHERE id = $1
            ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(offered.owner.as_uuid())
        .bind(offered.app.as_uuid())
        .bind(&offered.offer.owner_title)
        .execute(self.connection())
        .await;
        match opened.map_err(Error::from) {
            // The wall lets nothing in without an offer, or the app itself is gone: it was taken back
            // a moment ago.
            Err(Error::Refused { .. } | Error::Reference) => return Err(missing(Thing::Offer)),
            opened => opened?,
        };
        self.take_out(offered).await
    }

    /// Takes the offer out, now that it is answered. It is missing when it was taken back meanwhile,
    /// and then nothing comes of the answer.
    async fn take_out(&mut self, offered: &Offered) -> Result<()> {
        let taken =
            sqlx::query("DELETE FROM app_offers WHERE served_organization_id = $1 AND id = $2")
                .bind(self.organization())
                .bind(offered.offer.id.as_uuid())
                .execute(self.connection())
                .await?;
        if taken.rows_affected() == 0 {
            return Err(missing(Thing::Offer));
        }
        Ok(())
    }

    /// Writes the answer in the logs of both. Who gave it is told only here.
    async fn answered(mut self, by: &Acting, offered: Offered, accepted: bool) -> Result<Self> {
        let organization = self.settings(None).await?.organization;
        // One that was not accepted is not to be read here, so it goes by the title in the offer.
        let app = match self.app_here(&Ref::Id(offered.app)).await {
            Ok(app) => app.name,
            Err(_) => Mention {
                id: offered.app,
                name: offered.app.to_string(),
                title: offered.offer.app_title,
            },
        };
        let event = |app| Event::AppOfferAnswered {
            app,
            by: organization.clone(),
            accepted,
        };
        self.record(by.actor(), &event(app)).await?;
        if offered.owner == by.organization() {
            return Ok(self);
        }
        let word = std::mem::take(&mut self.word);
        let mut there = self.in_organization(offered.owner).await?;
        let app = there.own_app(&Ref::Id(offered.app)).await?;
        there.record(Actor::System, &event(app)).await?;
        let mut back = there.in_organization(by.organization()).await?;
        back.word = word;
        Ok(back)
    }

    async fn opened_apps(&mut self, page: Page<AppId>) -> Result<Listed<OpenedApp>> {
        let rows = sqlx::query(select_opened!(
            "AND s.organization_id <> $1 AND ($2::uuid IS NULL OR a.id > $2) ORDER BY a.id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(AppId::as_uuid))
        .bind(rows_of(page))
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read_opened)
    }

    async fn opened_app(&mut self, app: AppId) -> Result<OpenedApp> {
        let row = sqlx::query(select_opened!("AND a.id = $2"))
            .bind(self.organization())
            .bind(app.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        read_opened(&row.ok_or(missing(Thing::App))?)
    }
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests;
