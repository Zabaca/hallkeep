//! The organization's own settings and rules, roles inside Hallkeep and in its apps, who can open what,
//! and apps opened to others (ticket 14). As in [`crate::manage`], the transactions come first and the
//! queries after them.

use std::collections::{BTreeSet, HashMap, HashSet};

use hallkeep_core::{
    AccessId, Acting, Actor, AllKnownAgain, AppId, AppRole, AppRoleChange, AppRow, AskedAgain,
    EndedOrganization, Event, Failure, Given, Group, GroupChange, GroupId, Has, JOINED_LATELY,
    KeyLowered, KnownAt, Listed, MOST_APP_ROLES, Made, Member, MembershipId, MembershipRow,
    Mention, Method, NewAppRole, OFFERS_TO_ONE, OFFERS_WAITING, Offer, OfferId, Once, OpenedApp,
    Opening, OpeningFilter, OrganizationFailure, OrganizationId, OrganizationRow, Organizations,
    Page, Permission, PersonId, REFUSED_FOR, Ref, Role, RoleId, Rules, RulesChange, RulesNow,
    Served, Settings, SettingsChange, Thing, Through, Touches, judge_opening, would_let_in,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::apps::read_here;
use crate::called::{if_name_in, name_in};
use crate::error::{Error, Result, Taken};
use crate::manage::{
    Judged, TakingAway, before, each, group_named, id_and_name, listed, mention, missing, of_oidc,
    rows_of,
};
use crate::people::{Looked, is_called};
use crate::scope::{InOrganization, Tx};
use crate::tokens::{Ended, Gives};

/// How many people or apps are read at once to look who can open what. Those who cannot are passed
/// over here and not in the query, which would be a second way to decide it.
const LOOKED_AT: i64 = 1000;

/// An organization that has owners, none of whom gets in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockedOut {
    pub organization: String,
    /// Whether its rules let nobody in, or cannot be read. Then a recovery helps no owner, and the rules
    /// have to be mended with a key.
    pub by_broken_rules: bool,
}

impl Store {
    /// The organizations that no owner gets into with what they have, for whoever runs Hallkeep. The rules
    /// were met when they were made, but the mail server can have gone since. Those that take nothing but
    /// an outside login are passed over, as nobody can say yet who has one (ticket 44).
    pub async fn locked_out(&self) -> Result<Vec<LockedOut>> {
        let mut locked_out = Vec::new();
        for one in self.organizations().await? {
            let found = self.in_organization(one.id, |mut tx| async move {
                let found = tx.owners_locked_out().await?;
                Ok((tx, found))
            });
            if let Some(by_broken_rules) = found.await? {
                locked_out.push(LockedOut {
                    organization: one.name,
                    by_broken_rules,
                });
            }
        }
        Ok(locked_out)
    }
}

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
        self.change(by, permission, |mut tx, own| async move {
            let settings = tx.change_settings(&own, by, version, change).await?;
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
        self.take_away(by, permission, |tx, taking| async move {
            let (tx, rules) = tx.change_rules(&taking, by, version, change, now).await?;
            // What someone has proven is held against the rules each time that they open an app.
            Ok((tx, rules, Ended::no_access()))
        })
        .await
    }

    async fn end_organization(&self, by: &Acting, name: &str) -> Result<EndedOrganization> {
        self.end_by(by, name).await
    }

    async fn weigh_rules(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &RulesChange,
        now: OffsetDateTime,
    ) -> Result<Touches> {
        self.touched_by_rules(by, version, change, now).await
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
            tx.change_group(by, &was, change).await?;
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

    async fn take_role(
        &self,
        by: &Acting,
        from: MembershipId,
        role: Role,
    ) -> Result<(Member, Vec<KeyLowered>)> {
        self.take_away(by, Permission::ManagePeople, |mut tx, taking| async move {
            tx.person_now(from).await?;
            let keys = tx.take_role(&taking, by, from, role).await?;
            let person = tx.person_here(from).await?;
            Ok((tx, (person, keys), Ended::no_access()))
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
            let of = app.id;
            if tx.count_app_roles(of).await? >= MOST_APP_ROLES {
                return Err(OrganizationFailure::TooManyAppRoles.into());
            }
            tx.add_app_roles(by, &[(app, id, new)]).await?;
            let role = tx.app_role(of, &Ref::Id(id)).await?;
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
            tx.change_app_role(by, app.clone(), &was, change).await?;
            let role = tx.app_role(app.id, &Ref::Id(was.id)).await?;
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
        self.take_away(by, Permission::ManageApps, |mut tx, taking| async move {
            let app = tx.own_app(app).await?;
            let role = tx.app_role(app.id, role).await?;
            expected(version, role.version)?;
            let ended = tx.remove_app_role(&taking, by, app, &role).await?;
            Ok((tx, role, ended))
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

    async fn known_again(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        asked: &[AskedAgain],
    ) -> Result<AllKnownAgain> {
        self.read_one_moment(by, |mut tx| async move {
            let app = tx.own_app(app).await?.id;
            tx.key_is_for(by, app).await?;
            of_oidc(&tx.app(&Ref::Id(app)).await?)?;
            tx.known_again(app, asked).await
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
    ) -> Result<Listed<Opening<KnownAt>>> {
        self.read_one_moment(by, |mut tx| async move {
            let app = tx.app_here(app).await?;
            let shown = tx.as_shown().await?;
            let mut found = Found::new(filter, page.limit);
            // The people are read in the order of their organization and their ids, which one index has.
            tx.follow_indexes().await?;
            let mut after = page.after;
            while !found.is_full() {
                let rows = tx.people_and_grants(app.name.id, filter, after).await?;
                let Some(last) = rows.last() else { break };
                after = Some(last.0.id);
                for (who, ended_at, grants) in rows {
                    let member = shown.member(who.id, ended_at, &grants);
                    let opens = judge_opening(app.clone(), member, now);
                    found.look_at(who, opens, grants);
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
        self.read_one_moment(by, |mut tx| async move {
            let shown = tx.as_shown().await?;
            let ended_at = tx.person_here(person).await?.ended_at;
            let mut found = Found::new(filter, page.limit);
            let mut after = page.after;
            while !found.is_full() {
                let rows = tx.apps_and_grants(person, filter, after).await?;
                let Some(last) = rows.last() else { break };
                after = Some(last.0.name.id);
                for (app, grants) in rows {
                    let member = shown.member(person, ended_at, &grants);
                    let name = app.name.clone();
                    let opens = judge_opening(app, member, now);
                    found.look_at(name, opens, grants);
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
            // An organization does not have to be kept from its own offers.
            if to != by.organization() {
                tx.hold_offers_to(to).await?;
                if let Some(refused_at) = tx.refused_lately(to, now).await? {
                    let from = refused_at + REFUSED_FOR;
                    return Err(OrganizationFailure::OfferRefusedLately(from).into());
                }
                let waiting;
                (tx, waiting) = match tx.offers_waiting(to).await {
                    // As for an id that nobody has.
                    Err(Error::Ended) => return Err(OrganizationFailure::NobodyToOffer.into()),
                    waiting => waiting?,
                };
                if waiting.of_this_one >= OFFERS_TO_ONE {
                    return Err(OrganizationFailure::TooManyOffersToOne.into());
                }
                if waiting.of_all >= OFFERS_WAITING {
                    return Err(OrganizationFailure::TooManyOffersThere.into());
                }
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
            let ended = tx.tell_before_removal(&[app.id], Some(to)).await?;
            tx.close(app.id, to).await?;
            let event = Event::AppClosedTo {
                app,
                organization: called(&served),
            };
            tx.record(by.actor(), &event).await?;
            if is_open && to != by.organization() {
                tx.record_elsewhere(&[(to, event)], false).await?;
            }
            Ok((tx, served, ended))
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
            tx.hold_offers_to(by.organization()).await?;
            let offer = match tx.refused_as_it_waits(offer).await? {
                Some(offer) => offer,
                // Whoever made it took it back a short while ago. The no counts all the same, or they
                // could do that just before the answer and offer the same again.
                None => tx.refused_after_all(offer).await?,
            };
            let (owner, told) = (offer.owner, offer.offer.clone());
            tx = tx.answered(by, offer, false).await?;
            // No is said to whoever offers and not to the one app, or they would have the next in its
            // place. So the others go too. `offer_app` lets no more of them wait than a few.
            if owner != by.organization() {
                for other in tx.take_out_all_of(owner).await? {
                    tx = tx.answered(by, other, false).await?;
                }
                tx.forget_taken_back(owner).await?;
            }
            Ok((tx, told, Ended::no_access()))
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
            let known_there = tx.known_to_owner(app).await?;
            let own = Some(by.organization());
            let ended = tx.tell_before_removal(&[app], own).await?;
            tx.close(app, by.organization()).await?;
            let organization = tx.settings(None).await?.organization;
            let event = |organization| Event::AppClosedTo {
                app: here.name.clone(),
                organization,
            };
            tx.record(by.actor(), &event(organization)).await?;
            // What it is called by now is not told there.
            tx.record_there(&[(here.owner, event(known_there))]).await?;
            Ok((tx, opened, ended))
        })
        .await
    }
}

/// Refuses a change that was made for an earlier version. Nobody else changes anything in the
/// organization until this one is done.
pub(crate) fn expected(version: Option<i64>, is: i64) -> Result<()> {
    match version {
        Some(version) if version != is => Err(Failure::VersionOld(is).into()),
        _ => Ok(()),
    }
}

/// An organization of which nothing is known here but its id.
pub(crate) fn known_by_id(id: OrganizationId) -> Mention<OrganizationId> {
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

/// How many offers wait for the answer of an organization.
struct Waiting {
    of_this_one: i64,
    of_all: i64,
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
        title: name_in(row, "title")?,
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
        called: name.zip(if_name_in(row, "title")?),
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
        app_title: name_in(row, "app_title")?,
        owner_title: name_in(row, "organization_title")?,
        to: OrganizationId::from_uuid(row.try_get("served_organization_id")?),
        created_at: row.try_get("created_at")?,
    })
}

fn read_offered(row: &PgRow) -> Result<Offered> {
    let offer = read_offer(row)?;
    Ok(Offered {
        owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
        app: offer.app,
        offer,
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
        owner_title: if_name_in(row, "owner_title")?,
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
            "SELECT id, name::text, title::text, audit_retention_days, agents_need_approval, version,
                created_at
            FROM organizations WHERE id = $1",
        )
        .bind(self.organization())
        .fetch_one(self.connection())
        .await?;
        let days: i32 = row.try_get("audit_retention_days")?;
        let settings = Settings {
            organization: mention(&row, ["id", "name", "title"], OrganizationId::from_uuid)?,
            audit_kept_days: u16::try_from(days).unwrap_or(u16::MAX),
            agents_need_approval: row.try_get("agents_need_approval")?,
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
            "UPDATE organizations SET title = $2, audit_retention_days = $3, agents_need_approval = $4,
                version = version + 1
            WHERE id = $1",
        )
        .bind(self.organization())
        .bind(&settings.organization.title)
        .bind(i32::from(settings.audit_kept_days))
        .bind(settings.agents_need_approval)
        .execute(self.connection())
        .await
        .map_err(of_organization)?;
        Ok(())
    }

    pub(crate) async fn rules(&mut self, version: Option<i64>) -> Result<RulesNow> {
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

    pub(crate) async fn save_rules(&mut self, rules: &Rules) -> Result<()> {
        sqlx::query("UPDATE organizations SET rules = $2, version = version + 1 WHERE id = $1")
            .bind(self.organization())
            .bind(Json(rules))
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Refuses rules that would shut out the person who makes them, or every owner. What someone has
    /// to sign in with is theirs and shows in nothing but this. `was` are the rules until now: where the ways
    /// to sign in stay as they are, no owner loses one, so none is looked at. An outside login counts for
    /// nobody, however they came (part 5 of ticket 44 brings one that is the only way).
    ///
    /// Nor is an owner who joined or came back within [`JOINED_LATELY`]: by the refusal it would show
    /// whether they were here before, and so belong to another organization. Two are all the same. One is
    /// whoever is here longest, while the organization itself is as new, or it could not change its rules.
    /// Later that would tell: an owner can give the role up for a moment, so that a newcomer is the one. The
    /// other is whoever is signed in and makes them, who learns only of themselves. A key speaks for nobody
    /// in that.
    pub(crate) async fn leaves_someone_in(
        mut self,
        by: &Acting,
        was: &Rules,
        rules: &Rules,
        now: OffsetDateTime,
    ) -> Result<Self> {
        let mut maker = None;
        if let Through::Session { person, session } = by.through() {
            maker = Some(person);
            let mut own = self.as_person(person).await?;
            let row = own.session_row(session).await?;
            self = own.in_organization(by.organization()).await?;
            let row = row.ok_or(hallkeep_core::NotAllowed::Permission)?;
            would_let_in(&row, by.organization(), rules, now)
                .map_err(OrganizationFailure::RulesShutOutMaker)?;
            // What they showed of their own may be gone, or be a code by mail where none is sent any more,
            // so an owner is looked at below like the others.
        }
        let ways = |rules: &Rules| (rules.methods.clone(), rules.second_step);
        // What cannot be read shows other ways than those that are stored.
        if !was.are_unread() && ways(was) == ways(rules) {
            return Ok(self);
        }
        // With the other server away nobody would come in, also where there is no owner yet.
        let only_outside = rules.methods == BTreeSet::from([Method::OutsideLogin]);
        if !only_outside && self.an_owner_gets_in(maker, rules, now).await? {
            Ok(self)
        } else {
            Err(OrganizationFailure::RulesShutOutOwners.into())
        }
    }

    /// Whether an owner who counts gets in by these rules, with means of their own, or there is no owner at all.
    /// See [`Self::leaves_someone_in`].
    pub(crate) async fn an_owner_gets_in(
        &mut self,
        maker: Option<PersonId>,
        rules: &Rules,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let begun = sqlx::query_scalar("SELECT created_at FROM organizations WHERE id = $1")
            .bind(self.organization())
            .fetch_one(self.connection())
            .await?;
        let owners = self.owners_since(None).await?;
        let is_new = |since: OffsetDateTime| since > now - JOINED_LATELY;
        let first = owners.first().map(|(owner, _)| *owner);
        let first = first.filter(|_| is_new(begun));
        for (owner, since) in &owners {
            if is_new(*since) && ![first, maker].contains(&Some(*owner)) {
                continue;
            }
            // Of themselves they learn only what is theirs to know.
            let gets_in = if maker == Some(*owner) {
                self.has_means(*owner, rules).await?
            } else {
                self.is_counted_in(*owner, rules).await?
            };
            if gets_in {
                return Ok(true);
            }
        }
        // Without any owner there is none to shut out.
        Ok(owners.is_empty())
    }

    /// Whether no owner gets in, and if so, whether that is because the rules are broken.
    async fn owners_locked_out(&mut self) -> Result<Option<bool>> {
        let (owners, rules) = (self.owners(None).await?, self.rules(None).await?.rules);
        if owners.is_empty() || rules.take_only_outside() {
            return Ok(None);
        }
        if rules.fault().is_some() {
            return Ok(Some(true));
        }
        for owner in owners {
            if self.has_means(owner, &rules).await? {
                return Ok(None);
            }
        }
        Ok(Some(false))
    }

    /// Whether this person is an owner and has nothing that the rules take, nor has any other owner.
    pub(crate) async fn keeps_out_owner(&mut self, person: PersonId, has: &Has) -> Result<bool> {
        let (owners, rules) = (self.owners(None).await?, self.rules(None).await?.rules);
        if !owners.contains(&person) || !has.is_kept_out_by(&rules) {
            return Ok(false);
        }
        for owner in owners.into_iter().filter(|owner| *owner != person) {
            if self.has_means(owner, &rules).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Adds a passkey to what the rules take, and leaves all else in them.
    pub(crate) async fn take_passkeys_too(&mut self) -> Result<()> {
        let rules = self.rules(None).await?.rules;
        let mut methods = rules.methods.clone();
        methods.insert(Method::Passkey);
        let change = RulesChange {
            methods: Some(methods),
            ..RulesChange::default()
        };
        let (rules, changes) = rules.changed(&change)?;
        self.save_rules(&rules).await?;
        self.record(Actor::Operator, &Event::SignInRulesChanged { changes })
            .await
    }

    /// Whether what is refused to others may count on this owner to get in by these rules. Until they have
    /// said here that their address is theirs, they have no way in by it: whether they have shown it
    /// elsewhere would otherwise show in what is refused to whoever wrote it (refusal R43).
    pub(crate) async fn is_counted_in(&mut self, owner: PersonId, rules: &Rules) -> Result<bool> {
        let mut has = self.has_as(owner).await?;
        let said = self.has_said_address(owner).await?;
        has.address &= said;
        has.gets_codes &= said;
        Ok(has.can_meet(rules))
    }

    /// Whether this member said here that the address the organization has for them is theirs.
    pub(crate) async fn has_said_address(&mut self, person: PersonId) -> Result<bool> {
        let said = sqlx::query_scalar(
            "SELECT address_said FROM memberships
            WHERE organization_id = $1 AND person_id = $2 AND ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(person.as_uuid());
        Ok(said.fetch_one(self.connection()).await?)
    }

    /// Whether someone has what it takes to sign in by these rules, of their own. An outside login is the
    /// organization's.
    pub(crate) async fn has_means(&mut self, person: PersonId, rules: &Rules) -> Result<bool> {
        Ok(self.has_as(person).await?.can_meet(rules))
    }
}

/// Changes of an organization, for a request about one thing and for a plan about many. Each is judged
/// and written down here, so that neither way in can do what the other may not.
impl Tx<InOrganization> {
    pub(crate) async fn change_settings(
        &mut self,
        own: &Judged,
        by: &Acting,
        version: Option<i64>,
        change: &SettingsChange,
    ) -> Result<Settings> {
        let was = self.settings(version).await?;
        let (becomes, changes) = was.changed(change);
        if changes.is_empty() {
            return Ok(was);
        }
        // To shorten it and lengthen it again takes away what is older for good.
        if becomes.audit_kept_days < was.audit_kept_days && own.role() != Role::Owner {
            return Err(OrganizationFailure::LogShortenedByOwner.into());
        }
        self.save_settings(&becomes).await?;
        self.record(by.actor(), &Event::OrganizationChanged { changes })
            .await?;
        self.settings(None).await
    }

    pub(crate) async fn change_rules(
        mut self,
        _: &TakingAway,
        by: &Acting,
        version: Option<i64>,
        change: &RulesChange,
        now: OffsetDateTime,
    ) -> Result<(Self, RulesNow)> {
        let was = self.rules(version).await?;
        let (rules, changes) = was.rules.changed(change)?;
        if changes.is_empty() {
            return Ok((self, was));
        }
        let mut tx = self.leaves_someone_in(by, &was.rules, &rules, now).await?;
        tx.go_with_outside(&was.rules, &rules).await?;
        tx.save_rules(&rules).await?;
        tx.record(by.actor(), &Event::SignInRulesChanged { changes })
            .await?;
        let rules = tx.rules(None).await?;
        Ok((tx, rules))
    }

    pub(crate) async fn change_group(
        &mut self,
        by: &Acting,
        was: &Group,
        change: &GroupChange,
    ) -> Result<()> {
        let (becomes, changes) = was.changed(change);
        if changes.is_empty() {
            return Ok(());
        }
        self.save_group(&becomes).await?;
        let group = group_named(&becomes);
        self.record(by.actor(), &Event::GroupChanged { group, changes })
            .await
    }

    pub(crate) async fn add_app_roles(
        &mut self,
        by: &Acting,
        new: &[(Mention<AppId>, RoleId, &NewAppRole)],
    ) -> Result<()> {
        self.create_app_roles(new).await?;
        for (app, _, new) in new {
            let event = Event::AppRoleAdded {
                app: app.clone(),
                role: new.name.clone(),
            };
            self.record(by.actor(), &event).await?;
        }
        Ok(())
    }

    pub(crate) async fn change_app_role(
        &mut self,
        by: &Acting,
        app: Mention<AppId>,
        was: &AppRole,
        change: &AppRoleChange,
    ) -> Result<()> {
        let (becomes, changes) = was.changed(change);
        if changes.is_empty() {
            return Ok(());
        }
        self.save_app_role(&becomes).await?;
        let event = Event::AppRoleChanged {
            app,
            role: becomes.name,
            changes,
        };
        self.record(by.actor(), &event).await
    }

    pub(crate) async fn remove_app_role(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        app: Mention<AppId>,
        role: &AppRole,
    ) -> Result<Ended> {
        let id = app.id;
        self.hold_app_role(id, role.id).await?;
        // In every organization that the app is open to.
        let ended = self.end_what_rests_on(Gives::Role(role.id)).await?;
        let others = self.others_with_access(id, Some(role.id)).await?;
        let event = Event::AppRoleRemoved {
            app,
            role: role.name.clone(),
        };
        self.record(by.actor(), &event).await?;
        self.delete_app_role(id, role.id).await?;
        // The access that was given with it there went as well.
        let what: Vec<_> = others.map(|there| (there, event.clone())).collect();
        self.record_elsewhere(&what, false).await?;
        Ok(ended)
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
    pub(crate) async fn own_app(&mut self, app: &Ref<AppId>) -> Result<Mention<AppId>> {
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
        .bind(rows_of(&page))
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

    async fn count_app_roles(&mut self, app: AppId) -> Result<usize> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM roles WHERE organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        Ok(usize::try_from(count).unwrap_or(usize::MAX))
    }

    async fn create_app_roles(
        &mut self,
        new: &[(Mention<AppId>, RoleId, &NewAppRole)],
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO roles (organization_id, app_id, id, key, title)
            SELECT $1, new.* FROM unnest($2::uuid[], $3::uuid[], $4::text[], $5::text[]) AS new",
        )
        .bind(self.organization())
        .bind(each(new, |(app, ..)| app.id.as_uuid()))
        .bind(each(new, |(_, id, _)| id.as_uuid()))
        .bind(each(new, |(.., new)| new.name.clone()))
        .bind(each(new, |(.., new)| new.title.clone()))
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

    /// From here on nobody gives access with the role, in any organization, until this is done.
    async fn hold_app_role(&mut self, app: AppId, id: RoleId) -> Result<()> {
        sqlx::query(
            "SELECT FROM roles WHERE organization_id = $1 AND app_id = $2 AND id = $3 FOR UPDATE",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id.as_uuid())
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
    /// Whether this app opens for this person, as [`Organizations::what_opens`] says it.
    pub(crate) async fn opens(
        &mut self,
        app: AppRow,
        person: MembershipId,
        ended_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> Result<Result<BTreeSet<String>, hallkeep_core::Reason>> {
        let (one, of) = (person.as_uuid(), app.name.id.as_uuid());
        let mut grants = self.grants_of(&[one], &[of]).await?;
        let grants = grants.remove(&(one, of)).unwrap_or_default();
        let member = self.as_shown().await?.member(person, ended_at, &grants);
        Ok(judge_opening(app, member, now))
    }

    /// Whom of these members this app opens for, or would once it is on.
    pub(crate) async fn who_opens(
        &mut self,
        app: AppId,
        members: &[Uuid],
        now: OffsetDateTime,
    ) -> Result<HashSet<Uuid>> {
        let mut app = self.app_here(&Ref::Id(app)).await?;
        app.disabled_at = None;
        let of = app.name.id.as_uuid();
        let mut grants = self.grants_of(members, &[of]).await?;
        let shown = self.as_shown().await?;
        let mut found = HashSet::new();
        for id in members {
            let grants = grants.remove(&(*id, of)).unwrap_or_default();
            let member = shown.member(MembershipId::from_uuid(*id), None, &grants);
            if judge_opening(app.clone(), member, now).is_ok() {
                found.insert(*id);
            }
        }
        Ok(found)
    }

    async fn as_shown(&mut self) -> Result<Shown> {
        let Mention { name, title, .. } = self.settings(None).await?.organization;
        let rules = self.rules(None).await?.rules;
        Ok(Shown {
            organization: OrganizationId::from_uuid(self.organization()),
            row: OrganizationRow { name, title, rules },
        })
    }

    async fn people_and_grants(
        &mut self,
        app: AppId,
        filter: &OpeningFilter,
        after: Option<MembershipId>,
    ) -> Result<Vec<(KnownAt, Option<OffsetDateTime>, Vec<Given>)>> {
        let looked = Looked::for_words(filter.search.as_ref());
        let rows = sqlx::query(concat!(
            "SELECT m.id, m.name::text, m.ended_at,
                EXISTS (SELECT FROM app_person_ids i WHERE i.organization_id = $1
                    AND i.app_id = $8 AND i.person_id = m.person_id) AS known_before
            FROM memberships m
            WHERE m.organization_id = ANY (ARRAY[$1]) AND m.id > $2
                AND ($3 OR m.ended_at IS NULL) AND ($7::uuid IS NULL OR m.id = $7) AND ",
            is_called!("$4", "$5"),
            "
            ORDER BY m.organization_id, m.id LIMIT $6"
        ))
        .bind(self.organization())
        .bind(after.map_or(Uuid::nil(), MembershipId::as_uuid))
        .bind(filter.ended)
        .bind(looked.typed)
        .bind(&looked.plain)
        .bind(LOOKED_AT)
        .bind(filter.person.map(MembershipId::as_uuid))
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let ids: Vec<Uuid> = rows
            .iter()
            .map(|row| row.try_get("id"))
            .collect::<Result<_, _>>()?;
        let mut grants = self.grants_of(&ids, &[app.as_uuid()]).await?;
        let read = |row: &PgRow| {
            let id = row.try_get("id")?;
            let who = KnownAt {
                id: MembershipId::from_uuid(id),
                name: name_in(row, "name")?,
                known_before: row.try_get("known_before")?,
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
        let here = OrganizationId::from_uuid(self.organization());
        let person = person.as_uuid();
        let mut grants = self.grants_of(&[person], &ids).await?;
        let read = |row: &PgRow| {
            let app = read_here(row, here)?;
            let grants = grants.remove(&(person, app.name.id.as_uuid()));
            Ok((app, grants.unwrap_or_default()))
        };
        rows.iter().map(read).collect()
    }

    /// What was given of these apps to these people, by who and which app. Asked once for all of them:
    /// asked for each person in turn, a page of 5000 people took longer than a list may take.
    pub(crate) async fn grants_of(
        &mut self,
        people: &[Uuid],
        apps: &[Uuid],
    ) -> Result<HashMap<(Uuid, Uuid), Vec<Given>>> {
        let sql = grants_sql("$2", "$3", people.len() == 1);
        let rows: Vec<GrantRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(people)
            .bind(apps)
            .fetch_all(self.connection())
            .await?;
        Ok(given(rows))
    }
}

/// One thing that was given of an app to a person, as [`grants_sql`] reads it.
#[derive(sqlx::FromRow, serde::Deserialize)]
pub(crate) struct GrantRow {
    person: Uuid,
    app_id: Uuid,
    id: Uuid,
    group_id: Option<Uuid>,
    group_name: Option<String>,
    group_title: Option<crate::called::Called>,
    role: Option<String>,
}

/// By who and which app.
pub(crate) fn given(rows: Vec<GrantRow>) -> HashMap<(Uuid, Uuid), Vec<Given>> {
    let mut grants: HashMap<_, Vec<Given>> = HashMap::new();
    for row in rows {
        let group = row.group_id.map(|id| Mention {
            id: GroupId::from_uuid(id),
            name: row.group_name.unwrap_or_default(),
            title: row.group_title.map(|title| title.0).unwrap_or_default(),
        });
        grants
            .entry((row.person, row.app_id))
            .or_default()
            .push(Given {
                id: AccessId::from_uuid(row.id),
                group,
                role: row.role,
            });
    }
    grants
}

/// What was given of the apps `apps` to the `people`, both array expressions, of the organization `$1`.
pub(crate) fn grants_sql(people: &str, apps: &str, is_one: bool) -> String {
    // The same either way: from the person to their groups, or from what the apps were given to. For many
    // people the first reads all the groups of each. The OFFSETs keep the order in which it is written, and
    // the ORDER BY leaves one index for the group, once a caller has said to follow them.
    let through_groups = if is_one {
        format!(
            "SELECT i.membership_id, a.app_id, a.id, a.role_id, h.id, h.name::text, h.title::text
            FROM group_members i
            JOIN access a ON a.organization_id = $1 AND a.group_id = i.group_id
                AND a.app_id = ANY ({apps})
            JOIN groups h ON h.organization_id = $1 AND h.id = i.group_id
            WHERE i.organization_id = $1 AND i.membership_id = ANY ({people})"
        )
    } else {
        format!(
            "SELECT i.membership_id, a.app_id, a.id, a.role_id, a.group_id, a.name, a.title
            FROM (SELECT a.app_id, a.id, a.role_id, a.group_id, h.name, h.title
                FROM access a CROSS JOIN LATERAL (SELECT name::text, title::text FROM groups
                    WHERE organization_id = $1 AND id = a.group_id OFFSET 0) h
                WHERE a.organization_id = $1 AND a.app_id = ANY ({apps}) AND a.membership_id IS NULL
                OFFSET 0) a
            CROSS JOIN LATERAL (SELECT membership_id FROM group_members
                WHERE organization_id = $1 AND group_id = ANY (ARRAY[a.group_id])
                    AND membership_id = ANY ({people})
                ORDER BY group_id, membership_id OFFSET 0) i"
        )
    };
    format!(
        "SELECT g.*, r.key::text AS role FROM (
            SELECT a.membership_id AS person, a.app_id, a.id, a.role_id, NULL::uuid AS group_id,
                NULL AS group_name, NULL AS group_title
            FROM access a WHERE a.organization_id = $1 AND a.membership_id = ANY ({people})
                AND a.app_id = ANY ({apps})
            UNION ALL
            {through_groups}
        ) g LEFT JOIN roles r ON r.id = g.role_id ORDER BY g.id"
    )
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
        .bind(rows_of(&page))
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

    /// The other organizations that each of these apps is open to, with what they are called here.
    pub(crate) async fn others_served(
        &mut self,
        apps: &[AppId],
    ) -> Result<Vec<(AppId, OrganizationId, Mention<OrganizationId>)>> {
        let rows = sqlx::query(
            "SELECT app_id, served_organization_id AS id, served_name::text AS name,
                served_title::text AS title, true AS open, created_at AS since
            FROM app_organizations
            WHERE organization_id = $1 AND app_id = ANY ($2) AND served_organization_id <> $1
            ORDER BY app_id, served_organization_id",
        )
        .bind(self.organization())
        .bind(each(apps, |app| app.as_uuid()))
        .fetch_all(self.connection())
        .await?;
        let read = |row| {
            let served = read_served(row)?;
            let app = AppId::from_uuid(row.try_get("app_id")?);
            Ok((app, served.organization, called(&served)))
        };
        rows.iter().map(read).collect()
    }

    /// Those of them where someone was given access to the app, or with this role in it. Each is asked
    /// inside its own walls, since its access is not for the owner of the app to read, and not told
    /// to them either. However many there are, these are two statements.
    pub(crate) async fn others_with_access(
        &mut self,
        app: AppId,
        role: Option<RoleId>,
    ) -> Result<impl Iterator<Item = OrganizationId> + use<>> {
        let others = self.others_served(&[app]).await?;
        let others: Vec<Uuid> = each(&others, |(_, there, _)| there.as_uuid());
        let with_access: Vec<Uuid> = sqlx::query_scalar("SELECT others_with_access($1, $2, $3)")
            .bind(app.as_uuid())
            .bind(role.map(RoleId::as_uuid))
            .bind(others)
            .fetch_one(self.connection())
            .await?;
        Ok(with_access.into_iter().map(OrganizationId::from_uuid))
    }

    /// Whoever offers something to this organization, and whoever refuses there, waits from here on until
    /// this is done. Each offer is counted with all the others, and none slips in beside a refusal.
    async fn hold_offers_to(&mut self, to: OrganizationId) -> Result<()> {
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('offers to ' || $1::uuid::text, 0))",
        )
        .bind(to.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// When this organization was last told that the other one refuses something of it, if that is not
    /// long ago. The log is what remembers it: whoever made the offer can take that back, and not this.
    async fn refused_lately(
        &mut self,
        to: OrganizationId,
        now: OffsetDateTime,
    ) -> Result<Option<OffsetDateTime>> {
        let at = sqlx::query_scalar(
            "SELECT max(at) FROM audit_log
            WHERE organization_id = $1 AND kind = 'app_offer_answered' AND at > $3
                AND details -> 'accepted' = 'false'
                AND details -> 'by' ->> 'id' = $2::uuid::text",
        )
        .bind(self.organization())
        .bind(to.as_uuid())
        .bind(now - REFUSED_FOR)
        .fetch_one(self.connection())
        .await?;
        Ok(at)
    }

    /// Counts the offers that wait for the answer of an organization, of which this one can see only its
    /// own. They are held before ([`Self::hold_offers_to`]).
    async fn offers_waiting(self, to: OrganizationId) -> Result<(Self, Waiting)> {
        let here = OrganizationId::from_uuid(self.organization());
        let mut there = self.in_organization(to).await?;
        let row = sqlx::query(
            "SELECT count(*) FILTER (WHERE organization_id = $2) AS of_this_one, count(*) AS of_all
            FROM app_offers WHERE served_organization_id = $1",
        )
        .bind(there.organization())
        .bind(here.as_uuid())
        .fetch_one(there.connection())
        .await?;
        let waiting = Waiting {
            of_this_one: row.try_get("of_this_one")?,
            of_all: row.try_get("of_all")?,
        };
        Ok((there.in_organization(here).await?, waiting))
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
        .bind(rows_of(&page))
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
        read_offered(&row.ok_or(missing(Thing::Offer))?)
    }

    /// Takes out the offer that is refused, if it still waits.
    async fn refused_as_it_waits(&mut self, id: OfferId) -> Result<Option<Offered>> {
        let row = sqlx::query(
            "DELETE FROM app_offers WHERE served_organization_id = $1 AND id = $2
            RETURNING id, organization_id, app_id, served_organization_id, app_title::text,
                organization_title::text, created_at",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        row.as_ref().map(read_offered).transpose()
    }

    /// The same for one that was taken back less than [`REFUSED_FOR`] ago.
    async fn refused_after_all(&mut self, id: OfferId) -> Result<Offered> {
        let row = sqlx::query(
            "DELETE FROM offers_taken_back
            WHERE served_organization_id = $1 AND id = $2 AND taken_at > $3
            RETURNING id, organization_id, app_id, served_organization_id, app_title::text,
                organization_title::text, created_at",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(OffsetDateTime::now_utc() - REFUSED_FOR)
        .fetch_optional(self.connection())
        .await?;
        read_offered(&row.ok_or(missing(Thing::Offer))?)
    }

    /// Once a no has been said to an organization, there is nothing to add by another one of its offers.
    async fn forget_taken_back(&mut self, owner: OrganizationId) -> Result<()> {
        sqlx::query(
            "DELETE FROM offers_taken_back WHERE served_organization_id = $1 AND organization_id = $2",
        )
        .bind(self.organization())
        .bind(owner.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Takes out all that waits here of one organization, but for what it takes back at this moment.
    async fn take_out_all_of(&mut self, owner: OrganizationId) -> Result<Vec<Offered>> {
        let rows = sqlx::query(
            "DELETE FROM app_offers WHERE served_organization_id = $1 AND organization_id = $2
            RETURNING id, organization_id, app_id, served_organization_id, app_title::text,
                organization_title::text, created_at",
        )
        .bind(self.organization())
        .bind(owner.as_uuid())
        .fetch_all(self.connection())
        .await?;
        rows.iter().map(read_offered).collect()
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

    /// What this organization is called by the owner of an app that is open to it: as it was when it
    /// said yes.
    async fn known_to_owner(&mut self, app: AppId) -> Result<Mention<OrganizationId>> {
        let row = sqlx::query(
            "SELECT served_name::text AS name, served_title::text AS title FROM app_organizations
            WHERE served_organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let id = OrganizationId::from_uuid(self.organization());
        let name: Option<String> = row.try_get("name")?;
        Ok(match name.zip(if_name_in(&row, "title")?) {
            Some((name, title)) => Mention { id, name, title },
            None => known_by_id(id),
        })
    }

    /// Writes the answer in the logs of both. Who gave it is told only here, and to the one that made
    /// the offer not even which organization it was, beyond the id it knows, unless that says yes.
    async fn answered(mut self, by: &Acting, offered: Offered, accepted: bool) -> Result<Self> {
        let organization = self.settings(None).await?.organization;
        // One that was not accepted is not to be read here, so it goes by the title in the offer.
        let in_offer = offered.offer.app_title.clone();
        let app = match self.app_here(&Ref::Id(offered.app)).await {
            Ok(app) => app.name,
            Err(_) => Mention {
                id: offered.app,
                name: offered.app.to_string(),
                title: offered.offer.app_title,
            },
        };
        let known_there = if accepted {
            organization.clone()
        } else {
            known_by_id(organization.id)
        };
        let event = |app, by, belongs_to| Event::AppOfferAnswered {
            app,
            by,
            accepted,
            belongs_to,
        };
        let owner = Some(Mention {
            id: offered.owner,
            name: offered.owner.to_string(),
            title: offered.offer.owner_title,
        });
        self.record(by.actor(), &event(app, organization, owner))
            .await?;
        if offered.owner == by.organization() {
            return Ok(self);
        }
        let word = std::mem::take(&mut self.word);
        let mut there = match self.in_organization(offered.owner).await {
            // As for an offer that nobody made: that it has ended is not for others to know.
            Err(Error::Ended) => return Err(missing(Thing::Offer)),
            there => there?,
        };
        // The offer can be one that was taken back with its app.
        let app = match there.own_app(&Ref::Id(offered.app)).await {
            Ok(app) => app,
            Err(error) if error == missing(Thing::App) => Mention {
                id: offered.app,
                name: offered.app.to_string(),
                title: in_offer,
            },
            Err(error) => return Err(error),
        };
        there
            .record(Actor::System, &event(app, known_there, None))
            .await?;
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
        .bind(rows_of(&page))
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
pub(crate) mod tests {
    use std::time::Instant;

    use hallkeep_core::{
        AppChange, Decision, EntryFilter, GrantFilter, Holder, JobId, Management, Means, Missing,
        NewKey, NewMeans, NewPasskey, NotAllowed, Proven, Reason, RecoverWith, Sessions,
        SignedInBy, decide_access, decide_inside,
    };
    use time::Duration;

    use sqlx::{AssertSqlSafe, Executor};

    use super::*;
    use crate::changes::Walk;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Member as Person, Side, open, patient};

    const ABOVE: Error = Error::NotAllowed(NotAllowed::AboveOwnRole);
    const NOT_PERMITTED: Error = Error::NotAllowed(NotAllowed::Permission);
    const LAST_OWNER: Error = Error::NotAllowed(NotAllowed::LastOwner);

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn page<I>() -> Page<I> {
        Page {
            after: None,
            limit: 200,
        }
    }

    fn failure(why: OrganizationFailure) -> Error {
        why.into()
    }

    fn role_named(name: &str) -> NewAppRole {
        NewAppRole {
            name: name.to_owned(),
            title: "A role".to_owned(),
        }
    }

    fn methods(some: &[Method]) -> RulesChange {
        RulesChange {
            methods: Some(some.iter().copied().collect()),
            ..RulesChange::default()
        }
    }

    /// Makes these the only roles that someone holds.
    async fn set_roles(fixture: &Fixture, side: &Side, person: &Person, roles: &[Role]) {
        let names: Vec<_> = roles.iter().map(|role| role.as_str()).collect();
        let (organization, id) = (side.organization, person.membership);
        let sql = format!(
            "DELETE FROM membership_roles WHERE membership_id = '{id}';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, '{id}', id FROM roles
            WHERE organization_id = '{organization}' AND app_id IS NULL
                AND key = ANY ('{{{}}}'::text[])",
            names.join(",")
        );
        fixture.database.run(sql).await;
    }

    /// Rules that nobody can meet, as an organization can have them from before they were refused.
    async fn break_rules(fixture: &Fixture, side: &Side, rules: &str) {
        let sql = format!(
            "DO $$ DECLARE rule text; BEGIN
                SELECT pg_get_constraintdef(oid) INTO rule FROM pg_constraint
                    WHERE conname = 'rules_can_be_met';
                ALTER TABLE organizations DROP CONSTRAINT rules_can_be_met;
                UPDATE organizations SET rules = '{rules}' WHERE id = '{}';
                EXECUTE 'ALTER TABLE organizations ADD CONSTRAINT rules_can_be_met ' || rule;
            END $$",
            side.organization
        );
        fixture.database.run(sql).await;
    }

    /// This part's share of the changes that [`crate::changes`] makes. What a change needs to be there is
    /// put there beside it, so that each is made whatever became of the ones before.
    pub(crate) async fn every_change(walk: &mut Walk<'_>) {
        let (store, by, a, b) = (walk.store, walk.by, walk.side, &walk.fixture.b);
        let database = &walk.fixture.database;
        let (app, group) = (Ref::Id(a.app), Ref::Id(a.group));
        let member = a.member.membership;

        let change = SettingsChange {
            title: Some("Other".to_owned()),
            ..SettingsChange::default()
        };
        let done = store.change_settings(by, None, &change).await;
        walk.did("change_settings", done).await;
        let change = RulesChange {
            longest_hours: Some(100),
            ..RulesChange::default()
        };
        let done = store.change_rules(by, None, &change, now()).await;
        walk.did("change_rules", done).await;
        let change = GroupChange {
            title: Some("Other".to_owned()),
            ..GroupChange::default()
        };
        let done = store.change_group(by, &group, None, &change).await;
        walk.did("change_group", done).await;

        let done = store.give_role(by, member, Role::Helper).await;
        walk.did("give_role", done).await;
        let auditor = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{member}', '{}') ON CONFLICT DO NOTHING",
            a.organization, a.roles.auditor
        );
        database.run(auditor).await;
        let done = store.take_role(by, member, Role::Auditor).await;
        walk.did("take_role", done).await;

        let editor = Ref::Id(a.app_role);
        let viewer = role_named("viewer");
        let done = store.add_app_role(by, &app, &viewer, None, now()).await;
        walk.did("add_app_role", done).await;
        let change = AppRoleChange {
            title: Some("Other".to_owned()),
            ..AppRoleChange::default()
        };
        let done = store.change_app_role(by, &app, &editor, None, &change);
        walk.did("change_app_role", done.await).await;
        let done = store.remove_app_role(by, &app, &editor, None).await;
        walk.did("remove_app_role", done).await;

        let done = store.offer_app(by, &app, b.organization, None, now());
        walk.did("offer_app", done.await).await;
        let offered = |id: OfferId, app: AppId| {
            format!(
                "INSERT INTO app_offers (id, organization_id, app_id, served_organization_id, app_title,
                    organization_title)
                VALUES ('{id}', '{}', '{app}', '{}', 'Wiki', 'Organization b')
                ON CONFLICT (organization_id, app_id, served_organization_id)
                    DO UPDATE SET id = excluded.id",
                b.organization, a.organization
            )
        };
        let id = OfferId::new();
        database.run(offered(id, b.app)).await;
        let done = store.accept_offer(by, id).await;
        walk.did("accept_offer", done).await;
        let id = OfferId::new();
        database.run(offered(id, b.app)).await;
        let done = store.refuse_offer(by, id).await;
        walk.did("refuse_offer", done).await;
        // With somebody there who may open it.
        let open = |app: AppId, owner: &Side, served: &Side| {
            format!(
                "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                    VALUES ('{}', '{app}', '{there}') ON CONFLICT DO NOTHING;
                INSERT INTO access (id, organization_id, app_id, membership_id)
                    VALUES (gen_random_uuid(), '{there}', '{app}', '{}') ON CONFLICT DO NOTHING",
                owner.organization,
                served.member.membership,
                there = served.organization
            )
        };
        walk.prepare(open(b.app, b, a)).await;
        let done = store.give_up_app(by, b.app).await;
        walk.did("give_up_app", done).await;
        walk.prepare(open(a.app, a, b)).await;
        let done = store.close_app(by, &app, b.organization).await;
        walk.did("close_app to another", done).await;
        walk.prepare(open(a.app, a, a)).await;
        let done = store.close_app(by, &app, a.organization).await;
        walk.did("close_app to its own", done).await;
    }

    /// Refusal R19, for every role that someone can have, every role that the other one can have and
    /// every role that is given or taken, about someone else and about oneself.
    #[tokio::test]
    async fn nobody_grants_above_their_own_role_by_any_way() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        // So that it is never the last one that is in the way.
        set_roles(&fixture, a, &a.shared, &[Role::Owner]).await;
        let may = |by: Role, held: Role, role: Role| match by {
            Role::Owner => Ok(()),
            Role::Admin if held == Role::Owner || role == Role::Owner => Err(ABOVE),
            Role::Admin => Ok(()),
            Role::Helper | Role::Auditor | Role::Member => Err(NOT_PERMITTED),
        };
        let mut made = 0;
        for own in Role::ALL {
            for held in Role::ALL {
                for role in Role::ALL {
                    set_roles(&fixture, a, &a.admin, &[own]).await;
                    let by = inside(store, a, &a.admin).await;
                    assert_eq!(by.role(), own);

                    // Someone else.
                    set_roles(&fixture, a, &a.member, &[held]).await;
                    let to = a.member.membership;
                    let given = store.give_role(&by, to, role).await;
                    let expected = may(own, held, role).and_then(|()| match role == held {
                        true => Err(failure(OrganizationFailure::AlreadyHasRole)),
                        false => Ok(BTreeSet::from([held, role])),
                    });
                    let given = given.map(|member| member.roles);
                    assert_eq!(given, expected, "{own:?} gives {role:?} to a {held:?}");
                    set_roles(&fixture, a, &a.member, &[held]).await;
                    let taken = store.take_role(&by, to, role).await;
                    let expected = may(own, held, role).and_then(|()| match role == held {
                        true => Ok(BTreeSet::new()),
                        false => Err(failure(OrganizationFailure::RoleNotHeld)),
                    });
                    let taken = taken.map(|(member, _)| member.roles);
                    assert_eq!(taken, expected, "{own:?} takes {role:?} from a {held:?}");
                }
                // By making a key, for a new agent and for one that has the role.
                let by = inside(store, a, &a.admin).await;
                let name = format!("{}-{}", own.as_str(), held.as_str());
                let hash = |at: u8| [made * 2 + at; 32];
                let key = |agent: &str, role, at| NewKey {
                    agent: agent.to_owned(),
                    role,
                    read_only: false,
                    apps: None,
                    expires_at: now() + Duration::DAY,
                    may_end_sooner: false,
                    hash: hash(at),
                };
                let new = key(&name, Some(held), 0);
                let new = store.add_key(&by, &new, None, now()).await;
                assert_eq!(new.map(drop), may(own, held, held), "{name}");
                let there = format!(
                    "INSERT INTO agents (id, organization_id, name, role_id)
                    SELECT gen_random_uuid(), organization_id, 'has-{name}', id FROM roles
                    WHERE organization_id = '{}' AND app_id IS NULL AND key = '{}'",
                    a.organization,
                    held.as_str()
                );
                fixture.database.run(there).await;
                let there = key(&format!("has-{name}"), None, 1);
                let there = store.add_key(&by, &there, None, now()).await;
                assert_eq!(there.map(drop), may(own, held, held), "{name}");
                made += 1;
            }
            // Themselves.
            for role in Role::ALL {
                set_roles(&fixture, a, &a.admin, &[own]).await;
                let by = inside(store, a, &a.admin).await;
                let given = store.give_role(&by, a.admin.membership, role).await;
                let expected = may(own, own, role).and_then(|()| match role == own {
                    true => Err(failure(OrganizationFailure::AlreadyHasRole)),
                    false => Ok(BTreeSet::from([own, role])),
                });
                assert_eq!(given.map(|member| member.roles), expected, "{own:?}");
                let own = inside(store, a, &a.admin).await.role();
                assert!(own <= by.role().max(role) && (own <= by.role() || role < own));
            }
        }
    }

    /// An app's role can be called what a role inside Hallkeep is called, and be given to a group. None
    /// of that makes anyone something here.
    #[tokio::test]
    async fn a_role_in_an_app_and_a_group_give_nothing_inside() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let app = Ref::Id(a.app);
        let change = AppRoleChange {
            name: Some("owner".to_owned()),
            ..AppRoleChange::default()
        };
        let editor = Ref::Id(a.app_role);
        let renamed = store.change_app_role(&by, &app, &editor, None, &change);
        assert_eq!(renamed.await.unwrap().name, "owner");
        let admin = role_named("admin");
        let admin = store.add_app_role(&by, &app, &admin, None, now()).await;
        let admin = Ref::Id(admin.unwrap().into_inner().id);
        let to = [
            Holder::Group(Ref::Id(a.group)),
            Holder::Person(a.member.membership),
        ];
        for to in &to {
            let given = store.grant(&by, &app, to, Some(&admin), None, now()).await;
            let given = given.unwrap().into_inner();
            assert_eq!(given.role.as_deref(), Some("admin"));
        }
        let group = GroupChange {
            name: Some("owner".to_owned()),
            ..GroupChange::default()
        };
        let id = Ref::Id(a.group);
        store.change_group(&by, &id, None, &group).await.unwrap();
        let member = inside(store, a, &a.member).await;
        assert_eq!(member.role(), Role::Member);
        let refused = store.give_role(&member, a.member.membership, Role::Member);
        assert_eq!(refused.await.map(drop), Err(NOT_PERMITTED));
        // The one inside is not the app's either: what is taken is what was given here.
        let taken = store.take_role(&by, a.member.membership, Role::Admin).await;
        let refused = failure(OrganizationFailure::RoleNotHeld);
        assert_eq!(taken.map(drop), Err(refused));
    }

    /// Several owners take the role from each other and from themselves, end each other's memberships and
    /// are turned off, over two copies of the program, all at once. One stays, whatever comes first.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_owner_stays_however_many_remove_each_other_at_once() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let other = open(&fixture.database.url()).await;
        let people = [&a.admin, &a.member, &a.shared];
        let owners = format!(
            "SELECT count(*) FROM membership_roles h JOIN roles r ON r.id = h.role_id
            JOIN memberships m ON m.id = h.membership_id
            WHERE h.organization_id = '{}' AND r.key = 'owner' AND m.ended_at IS NULL",
            a.organization
        );
        let (mut done, mut last) = (0, 0);
        for round in 0..12 {
            for person in people {
                set_roles(&fixture, a, person, &[Role::Owner]).await;
            }
            let mut acting = Vec::new();
            for person in people {
                acting.push(inside(&fixture.store, a, person).await);
            }
            let operator = Acting::operator(a.organization);
            acting.push(operator);
            let mut tries = Vec::new();
            for (at, by) in acting.iter().enumerate() {
                for (of, person) in people.iter().enumerate() {
                    let store = if (at + of + round) % 2 == 0 {
                        &fixture.store
                    } else {
                        &other
                    };
                    tries.push(store.take_role(by, person.membership, Role::Owner));
                }
            }
            // A different one begins each time.
            let from = round % tries.len();
            tries.rotate_left(from);
            let mut running: Vec<_> = tries.into_iter().map(Box::pin).collect();
            let results = std::future::poll_fn(|context| {
                use std::future::Future;
                use std::task::Poll;
                let mut left = Vec::new();
                for mut one in std::mem::take(&mut running) {
                    match one.as_mut().poll(context) {
                        Poll::Ready(Ok(_)) => done += 1,
                        Poll::Ready(Err(refused)) => {
                            if refused == LAST_OWNER {
                                last += 1;
                            }
                            let held = failure(OrganizationFailure::RoleNotHeld);
                            assert!(
                                matches!(refused, Error::NotAllowed(_)) || refused == held,
                                "{refused:?}"
                            );
                        }
                        Poll::Pending => left.push(one),
                    }
                }
                running = left;
                if running.is_empty() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            });
            results.await;
            assert_eq!(fixture.database.value(owners.clone()).await, "1");
        }
        // In each round two lost it, and somebody was told that the last one cannot.
        assert_eq!(done, 24);
        assert!(last >= 12, "{last}");
    }

    #[tokio::test]
    async fn rules_that_shut_out_their_maker_or_every_owner_are_refused() {
        use OrganizationFailure::{RulesNobodyMeets, RulesShutOutMaker, RulesShutOutOwners};
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let before = store.sign_in_rules(&operator).await.unwrap();
        let code = methods(&[Method::EmailCode]);
        let passkey = methods(&[Method::Passkey]);

        // The admin signed in with a passkey. There is no owner to ask about yet.
        let admin = inside(store, a, &a.admin).await;
        let refused = store.change_rules(&admin, None, &code, now()).await;
        let missing = Missing::Method(BTreeSet::from([Method::EmailCode]));
        assert_eq!(refused, Err(failure(RulesShutOutMaker(missing))));
        let sql = format!(
            "UPDATE session_presence SET last_seen_at = now() - interval '1 minute',
                idle_seconds = 1200 WHERE session_id = '{}'",
            a.admin.session.as_uuid()
        );
        fixture.database.run(sql).await;
        let short = RulesChange {
            idle_minutes: Some(20),
            ..RulesChange::default()
        };
        let refused = store.change_rules(&admin, None, &short, now()).await;
        assert!(matches!(
            refused,
            Err(Error::Management(Failure::Organization(RulesShutOutMaker(
                _
            ))))
        ));
        let none = methods(&[]);
        let refused = store.change_rules(&operator, None, &none, now()).await;
        assert!(matches!(
            refused,
            Err(Error::Management(Failure::Organization(RulesNobodyMeets(
                _
            ))))
        ));
        assert_eq!(store.sign_in_rules(&operator).await.unwrap(), before);

        // Now an owner, who has a password and no second step that was shown to work.
        set_roles(&fixture, a, &a.member, &[Role::Owner]).await;
        let owner = a.member.person.as_uuid();
        let shut_out = Err(failure(RulesShutOutOwners));
        let password = methods(&[Method::Password]);
        let (by_key, _) = agent(store, a, "ops", [7; 32]).await;
        for by in [&operator, &by_key] {
            for (change, first) in [
                (&password, None),
                (&code, None),
                (&methods(&[Method::OutsideLogin]), None),
                (
                    &passkey,
                    Some(format!("DELETE FROM passkeys WHERE person_id = '{owner}'")),
                ),
            ] {
                if let Some(first) = first {
                    fixture.database.run(first).await;
                }
                let refused = store.change_rules(by, None, change, now()).await;
                assert_eq!(refused, shut_out, "{change:?}");
            }
        }
        // An admin whom they would let in does not shut out the owner either.
        let refused = store.change_rules(&admin, None, &passkey, now()).await;
        assert_eq!(refused, shut_out);
        assert_eq!(store.sign_in_rules(&operator).await.unwrap(), before);

        // With the second step they can.
        let step =
            format!("UPDATE second_steps SET confirmed_at = now() WHERE person_id = '{owner}'");
        fixture.database.run(step).await;
        let changed = store.change_rules(&operator, None, &password, now()).await;
        let changed = changed.unwrap();
        assert_eq!(changed.rules.methods, BTreeSet::from([Method::Password]));
        assert_eq!(changed.version, before.version + 1);
        // An owner who is disabled is no reason, and shows in nothing.
        let sql = format!("UPDATE people SET disabled_at = now() WHERE id = '{owner}'");
        fixture.database.run(sql).await;
        let changed = store.change_rules(&operator, None, &passkey, now()).await;
        assert_eq!(changed.unwrap().version, before.version + 2);

        let kinds = EntryFilter {
            kind: Some("sign_in_rules_changed".to_owned()),
            ..EntryFilter::default()
        };
        let entries = store.entries(&operator, &kinds, page()).await.unwrap();
        assert_eq!(entries.items.len(), 2, "what was refused is not in the log");
        assert!(entries.items[1].details.contains("passkey, password"));
    }

    /// Refusal R19: nobody has the organization take nothing but its outside login, also an owner who came by it and
    /// has a passkey. With the other server away nobody would come in.
    #[tokio::test]
    async fn an_outside_login_is_never_left_as_the_only_way() {
        use Method::{OutsideLogin, Passkey};
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        break_rules(&fixture, a, r#"{"methods": ["passkey", "outside_login"]}"#).await;
        let outside = SignedInBy::OutsideLogin(a.outside);
        let only_outside = methods(&[OutsideLogin]);
        let refused = Err(failure(OrganizationFailure::RulesShutOutOwners));
        for (n, (role, by)) in (0..).zip([
            (Role::Admin, outside),
            (Role::Owner, SignedInBy::Passkey),
            (Role::Owner, outside),
        ]) {
            set_roles(&fixture, a, &a.admin, &[role]).await;
            if role == Role::Admin {
                set_roles(&fixture, a, &a.member, &[Role::Owner]).await;
            } else {
                set_roles(&fixture, a, &a.member, &[]).await;
            }
            let person = a.admin.person;
            let cookie = [80 + n; 32];
            fixture.database.run("DELETE FROM sessions").await;
            let session = store.start_session(person, by, cookie, now()).await;
            let mut session = session.unwrap().unwrap();
            if by == outside {
                // It never says that somebody is there just now (R60).
                let inside = decide_inside(store, person, a.organization, session, now()).await;
                let inside = inside.unwrap().unwrap();
                let alone = store.change_rules(&inside, None, &only_outside, now());
                assert!(alone.await.is_err(), "{role:?}");
                let passkey = Proven::SignIn(SignedInBy::Passkey);
                let too = store.step_up(person, session, passkey, [90 + n; 32], now());
                session = too.await.unwrap().unwrap();
            }
            let inside = decide_inside(store, person, a.organization, session, now()).await;
            let inside = inside.unwrap().unwrap();
            let changed = store
                .change_rules(&inside, None, &only_outside, now())
                .await;
            if by == outside {
                assert_eq!(changed, refused, "{role:?}");
                // Beside something of their own they may.
                let beside = methods(&[Passkey, OutsideLogin]);
                let changed = store.change_rules(&inside, None, &beside, now()).await;
                assert!(changed.is_ok(), "{role:?} {changed:?}");
            } else {
                assert!(changed.is_err(), "{role:?} {changed:?}");
            }
        }
        // Nor whoever runs it, where there is no owner whom it would shut out.
        set_roles(&fixture, a, &a.admin, &[]).await;
        let operator = Acting::operator(a.organization);
        let alone = store.change_rules(&operator, None, &only_outside, now());
        assert_eq!(alone.await, refused);
        let rules = store.sign_in_rules(&operator).await.unwrap().rules;
        assert_eq!(rules.methods, BTreeSet::from([Passkey, OutsideLogin]));
    }

    /// Refusal R19: a code that nobody sends lets no owner in, and neither does a password that there is no
    /// address to type with.
    #[tokio::test]
    async fn rules_that_no_owner_can_meet_without_mail_or_an_address_are_refused() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        set_roles(&fixture, a, &a.member, &[Role::Owner]).await;
        let owner = a.member.person.as_uuid();
        let step =
            format!("UPDATE second_steps SET confirmed_at = now() WHERE person_id = '{owner}'");
        fixture.database.run(step).await;
        let shut_out = failure(OrganizationFailure::RulesShutOutOwners);
        let code = methods(&[Method::EmailCode]);
        let without = store.with_mail(false);
        let refused = without.change_rules(&operator, None, &code, now()).await;
        assert_eq!(refused, Err(shut_out.clone()));
        let changed = store.change_rules(&operator, None, &code, now()).await;
        changed.unwrap();
        // With those rules, someone else who only gets codes is no other owner without mail either.
        set_roles(&fixture, a, &a.admin, &[Role::Owner]).await;
        let last = a.admin.membership;
        let taken = without.take_role(&operator, last, Role::Owner).await;
        assert_eq!(taken.map(drop), Err(LAST_OWNER));
        store.take_role(&operator, last, Role::Owner).await.unwrap();

        let unread =
            format!("UPDATE person_emails SET verified_at = NULL WHERE person_id = '{owner}'");
        fixture.database.run(unread).await;
        let password = methods(&[Method::Password]);
        let refused = store.change_rules(&operator, None, &password, now()).await;
        assert_eq!(refused, Err(shut_out));
    }

    /// Refusal R19: a link from the machine itself has an organization take a passkey too where no owner
    /// gets in any more, and changes nothing anywhere else.
    #[tokio::test]
    async fn only_a_link_from_the_machine_opens_what_no_owner_gets_into() {
        const LINK: [u8; 32] = [7; 32];
        const CODES: &str =
            r#"{"methods": ["email_code"], "second_step": false, "idle_minutes": 60}"#;
        const PASSWORDS: &str = r#"{"methods": ["password"], "second_step": false}"#;
        const NO_ADDRESS: &str = "UPDATE person_emails SET verified_at = NULL
            WHERE person_id = (SELECT id FROM people WHERE name = 'shared')";
        const OTHER_IS_DISABLED: &str = "UPDATE people SET disabled_at = now()
            WHERE id IN (SELECT person_id FROM memberships WHERE address = 'member@example.com')";
        let nothing = String::new();
        let no_address = NO_ADDRESS.to_owned();
        let and_disabled = format!("{NO_ADDRESS}; {OTHER_IS_DISABLED}");
        for (what, rules, mail, printed, change, locked_out, opens) in [
            ("no mail", CODES, false, true, &nothing, Some(false), true),
            ("mail", CODES, true, true, &nothing, None, false),
            (
                "a link by mail",
                CODES,
                false,
                false,
                &nothing,
                Some(false),
                false,
            ),
            (
                "another owner",
                PASSWORDS,
                false,
                true,
                &no_address,
                None,
                false,
            ),
            (
                "one who is disabled",
                PASSWORDS,
                false,
                true,
                &and_disabled,
                Some(false),
                true,
            ),
            (
                "outside",
                r#"{"methods": ["outside_login"]}"#,
                false,
                true,
                &nothing,
                None,
                false,
            ),
            (
                "no time",
                r#"{"methods": ["email_code"], "idle_minutes": 0}"#,
                false,
                true,
                &nothing,
                Some(true),
                false,
            ),
            (
                "unread",
                r#"{"methods": ["email_code"], "later": 1}"#,
                false,
                true,
                &nothing,
                Some(true),
                false,
            ),
        ] {
            let fixture = Fixture::create().await;
            let (a, b) = (&fixture.a, &fixture.b);
            let store = &fixture.store.with_mail(mail);
            set_roles(&fixture, a, &a.shared, &[Role::Owner]).await;
            set_roles(&fixture, a, &a.member, &[Role::Owner]).await;
            // Only the codes are out of reach for everybody.
            break_rules(&fixture, a, rules).await;
            // There they are no owner.
            break_rules(&fixture, b, CODES).await;
            fixture.database.run(change.clone()).await;
            let found = store.locked_out().await.unwrap();
            let found: Vec<_> = found
                .iter()
                .map(|one| (one.organization.as_str(), one.by_broken_rules))
                .collect();
            let expected: Vec<_> = locked_out
                .map(|broken| ("org-a", broken))
                .into_iter()
                .collect();
            assert_eq!(found, expected, "{what}");

            if printed {
                let made = store
                    .add_recovery_link(Some("shared@example.com"), None, LINK, now())
                    .await;
                assert!(
                    matches!(made, Ok(crate::Recovery::Made(_))),
                    "{what}: {made:?}"
                );
            } else {
                let to = store
                    .to_recover(Some("shared@example.com"), None, JobId::new(), now())
                    .await;
                let to = to.unwrap().unwrap();
                store
                    .add_link_to_send(LINK, &to, None, JobId::new(), now())
                    .await
                    .unwrap();
            }
            let all = "SELECT string_agg(rules::text, ' ' ORDER BY name) FROM organizations";
            let before = fixture.database.value(all).await;
            let link = store
                .recovering(LINK, [8; 32], now())
                .await
                .unwrap()
                .unwrap();
            let named = if opens {
                vec!["Organization a".to_owned()]
            } else {
                vec![]
            };
            assert_eq!(link.opens, named, "{what}");
            assert_eq!(fixture.database.value(all).await, before, "{what}");
            let recovery = RecoverWith {
                link: LINK,
                browser: [8; 32],
                person: fixture.shared,
                means: NewMeans::Passkey(NewPasskey {
                    credential_id: vec![1; 16],
                    credential: "{}".to_owned(),
                    name: "Phone".to_owned(),
                }),
                keeps_old: Some(true),
                letter: None,
            };
            // They are back in any case.
            let done = store.recover(&recovery, now()).await;
            assert!(matches!(done, Ok(Some(_))), "{what} {done:?}");
            let logged = "SELECT string_agg(actor || ' ' || organization_id, ' ') FROM audit_log
                WHERE kind = 'sign_in_rules_changed'";
            if !opens {
                assert_eq!(fixture.database.value(all).await, before, "{what}");
                continue;
            }
            assert_eq!(store.locked_out().await, Ok(vec![]), "{what}");
            assert_eq!(
                fixture.database.value(logged).await,
                format!("operator {}", a.organization)
            );
            let mut expected: Rules = serde_json::from_str(rules).unwrap();
            expected.methods.insert(Method::Passkey);
            let operator = Acting::operator(a.organization);
            let becomes = store.sign_in_rules(&operator).await.unwrap().rules;
            assert_eq!(becomes, expected, "{what}");
            let elsewhere = format!(
                "SELECT rules::text FROM organizations WHERE id = '{}'",
                b.organization
            );
            assert!(!fixture.database.value(&elsewhere).await.contains("passkey"));
        }
    }

    /// What is added for an owner goes into the rules as they are at that moment.
    #[tokio::test]
    async fn rules_that_change_while_an_owner_gets_back_in_stay() {
        const LINK: [u8; 32] = [7; 32];
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store.with_mail(false), &fixture.a);
        set_roles(&fixture, a, &a.member, &[Role::Owner]).await;
        let codes = r#"{"methods": ["email_code"], "second_step": false, "idle_minutes": 60}"#;
        break_rules(&fixture, a, codes).await;
        let made = store.add_recovery_link(None, None, LINK, now()).await;
        assert!(matches!(made, Ok(crate::Recovery::Made(_))), "{made:?}");
        let recovery = RecoverWith {
            link: LINK,
            browser: [8; 32],
            person: a.member.person,
            means: NewMeans::Passkey(NewPasskey {
                credential_id: vec![1; 16],
                credential: "{}".to_owned(),
                name: "Phone".to_owned(),
            }),
            keeps_old: Some(true),
            letter: None,
        };
        let mut other = fixture.database.superuser().await;
        let shorter = format!(
            "BEGIN; UPDATE organizations SET rules = jsonb_set(rules, '{{idle_minutes}}', '30')
            WHERE id = '{}'",
            a.organization
        );
        other.execute(AssertSqlSafe(shorter)).await.unwrap();
        let saved = async {
            fixture.database.until_one_waits().await;
            other.execute("COMMIT").await.unwrap();
        };
        let (done, _) = tokio::join!(store.recover(&recovery, now()), saved);
        assert!(matches!(done, Ok(Some(_))), "{done:?}");
        let operator = Acting::operator(a.organization);
        let rules = store.sign_in_rules(&operator).await.unwrap().rules;
        assert_eq!(rules.idle_minutes, 30);
        assert!(rules.methods.contains(&Method::Passkey));
    }

    /// Refusal R21: the role that counts is the one that whoever makes the rules has when they are made.
    #[tokio::test]
    async fn an_owner_who_was_lowered_meanwhile_does_not_shut_out_the_others() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        for owner in [&a.admin, &a.member] {
            set_roles(&fixture, a, owner, &[Role::Owner]).await;
        }
        let other = a.member.person.as_uuid();
        let sql = format!("DELETE FROM passkeys WHERE person_id = '{other}'");
        fixture.database.run(sql).await;
        let by = inside(store, a, &a.admin).await;
        assert_eq!(by.role(), Role::Owner);
        set_roles(&fixture, a, &a.admin, &[Role::Admin]).await;
        let passkey = methods(&[Method::Passkey]);
        let refused = store.change_rules(&by, None, &passkey, now()).await;
        let shut_out = failure(OrganizationFailure::RulesShutOutOwners);
        assert_eq!(refused, Err(shut_out));
        // As an owner they may, since they are in themselves.
        set_roles(&fixture, a, &a.admin, &[Role::Owner]).await;
        let changed = store.change_rules(&by, None, &passkey, now()).await;
        changed.unwrap();
    }

    /// Refusal R43: what is refused because no owner would get in says nothing of whether an owner has shown
    /// an address that somebody else wrote for them. Until they have said here that it is theirs, they count
    /// as having no way in by it.
    #[tokio::test]
    async fn no_refusal_for_the_owners_tells_whether_a_written_address_was_shown() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let (admin, member) = (a.admin.person.as_uuid(), a.member.person.as_uuid());
        let code = methods(&[Method::EmailCode]);
        let taken = |answer: Result<()>| if answer.is_ok() { "done" } else { "refused" };
        for said in [false, true] {
            let mut answers = Vec::new();
            for shown in ["now()", "NULL"] {
                // Two owners: one has nothing that a code by mail goes to, the other an address that was
                // written, which they have shown elsewhere or not.
                for owner in [&a.admin, &a.member] {
                    set_roles(&fixture, a, owner, &[Role::Owner]).await;
                }
                let sql = format!(
                    "SET session_replication_role = replica;
                    UPDATE organizations SET rules = '{{\"second_step\": false}}' WHERE id = '{0}';
                    -- Who joined lately is not counted anyway.
                    UPDATE memberships SET created_at = now() - interval '30 days';
                    DELETE FROM person_emails WHERE person_id IN ('{1}', '{member}');
                    INSERT INTO person_emails (id, person_id, address, verified_at)
                        VALUES (gen_random_uuid(), '{member}', 'guess@example.com', {shown});
                    UPDATE memberships SET address = 'guess@example.com', address_said = {said}
                        WHERE id = '{2}'",
                    a.organization, admin, a.member.membership
                );
                fixture.database.run(&sql).await;
                let weighed = store.weigh_rules(&operator, None, &code, now()).await;
                let changed = store.change_rules(&operator, None, &code, now()).await;
                fixture.database.run(&sql).await;
                // Ending an owner is judged by the rules there are, so those are now the ones asked for.
                let in_force = format!(
                    "UPDATE organizations SET rules = rules || '{{\"methods\": [\"email_code\"]}}'
                    WHERE id = '{}'",
                    a.organization
                );
                fixture.database.run(&in_force).await;
                let lost = store.take_role(&operator, a.admin.membership, Role::Owner);
                let lost = lost.await.map(drop);
                answers.push([weighed.map(drop), changed.map(drop), lost].map(taken));
            }
            let refused = ["refused"; 3];
            if said {
                assert_eq!(
                    answers,
                    [["done"; 3], refused],
                    "nothing asked here would show it"
                );
            } else {
                assert_eq!(answers, [refused, refused]);
            }
        }
    }

    /// Refusal R43, for a password too: it is typed with an address, so an address that was only written for
    /// an owner does not make it a way in either. Of themselves, signed in, they are not told a different thing
    /// than what is so.
    #[tokio::test]
    async fn a_password_counts_no_more_than_the_address_that_goes_with_it() {
        for said in [false, true] {
            for shown in ["now()", "NULL"] {
                let fixture = Fixture::create().await;
                let (store, a) = (&fixture.store, &fixture.a);
                let member = a.member.person.as_uuid();
                set_roles(&fixture, a, &a.member, &[Role::Owner]).await;
                let sql = format!(
                    "SET session_replication_role = replica;
                    UPDATE organizations SET rules =
                        '{{\"methods\": [\"passkey\", \"email_code\"], \"second_step\": false}}' WHERE id = '{0}';
                    DELETE FROM membership_roles h USING roles r WHERE r.id = h.role_id AND r.key = 'owner'
                        AND h.organization_id = '{0}' AND h.membership_id <> '{1}';
                    UPDATE memberships SET created_at = now() - interval '30 days';
                    DELETE FROM passkeys WHERE person_id = '{member}';
                    DELETE FROM person_emails WHERE person_id = '{member}';
                    INSERT INTO person_emails (id, person_id, address, verified_at)
                        VALUES (gen_random_uuid(), '{member}', 'guess@example.com', {shown});
                    UPDATE memberships SET address = 'guess@example.com', address_said = {said} WHERE id = '{1}'",
                    a.organization, a.member.membership
                );
                fixture.database.run(&sql).await;
                // They signed in with a passkey that is gone since.
                let password = methods(&[Method::Passkey, Method::Password]);
                let by = Acting::operator(a.organization);
                let others = store.weigh_rules(&by, None, &password, now()).await;
                assert_eq!(
                    others.is_ok(),
                    said && shown == "now()",
                    "said {said}, shown {shown}"
                );

                let own = inside(store, a, &a.member).await;
                let own = store.weigh_rules(&own, None, &password, now()).await;
                assert_eq!(
                    own.is_ok(),
                    shown == "now()",
                    "their own: said {said}, shown {shown}: {own:?}"
                );
            }
        }
    }

    /// Refusal R19: of the owners there is always one who can get in by the rules there are.
    #[tokio::test]
    async fn the_last_owner_is_one_who_can_get_in() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        for owner in [&a.admin, &a.member] {
            set_roles(&fixture, a, owner, &[Role::Owner]).await;
        }
        let (one, two) = (a.admin.membership, a.member.membership);
        let other = a.member.person.as_uuid();
        let passkey = format!("FROM passkeys WHERE person_id = '{other}'");
        let sql = format!("CREATE TABLE kept AS SELECT * {passkey}; DELETE {passkey}");
        fixture.database.run(sql).await;
        let rules = methods(&[Method::Passkey]);
        let owner = inside(store, a, &a.admin).await;
        let set = store.change_rules(&owner, None, &rules, now()).await;
        set.unwrap();
        for by in [&owner, &operator] {
            let taken = store.take_role(by, one, Role::Owner).await;
            assert_eq!(taken.map(drop), Err(LAST_OWNER));
            let ended = crate::testing::end_membership(store, by, one).await;
            assert_eq!(ended, Err(LAST_OWNER));
        }
        // Rules that nobody can meet say nothing about one owner or another.
        break_rules(&fixture, a, r#"{"methods": []}"#).await;
        store.take_role(&operator, one, Role::Owner).await.unwrap();
        set_roles(&fixture, a, &a.admin, &[Role::Owner]).await;
        break_rules(&fixture, a, r#"{"methods": ["passkey"]}"#).await;
        // The one who does it is here, whatever they could sign in with the next time.
        let here = inside(store, a, &a.member).await;
        store.take_role(&here, one, Role::Owner).await.unwrap();
        set_roles(&fixture, a, &a.admin, &[Role::Owner]).await;
        let back = "INSERT INTO passkeys SELECT * FROM kept";
        fixture.database.run(back).await;
        store.take_role(&owner, one, Role::Owner).await.unwrap();
        let last = store.take_role(&operator, two, Role::Owner).await;
        assert_eq!(last.map(drop), Err(LAST_OWNER));
    }

    /// The log can be kept for longer by an admin. For less time only by an owner, whatever they were when
    /// they asked.
    #[tokio::test]
    async fn only_an_owner_shortens_the_log() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let days = |days: u16| SettingsChange {
            audit_kept_days: Some(days),
            ..SettingsChange::default()
        };
        set_roles(&fixture, a, &a.admin, &[Role::Owner]).await;
        let owner = inside(store, a, &a.admin).await;
        set_roles(&fixture, a, &a.admin, &[Role::Admin]).await;
        let admin = inside(store, a, &a.admin).await;
        for by in [&owner, &admin] {
            let shorter = store.change_settings(by, None, &days(364)).await;
            let refused = failure(OrganizationFailure::LogShortenedByOwner);
            assert_eq!(shorter, Err(refused));
        }
        for kept in [366, 366] {
            let longer = store.change_settings(&admin, None, &days(kept)).await;
            assert_eq!(longer.unwrap().audit_kept_days, kept);
        }
        set_roles(&fixture, a, &a.admin, &[Role::Owner]).await;
        let shorter = store.change_settings(&owner, None, &days(30)).await;
        assert_eq!(shorter.unwrap().audit_kept_days, 30);
    }

    /// While it is looked at, an app is turned off, or the rules shut everyone out, and access is given with
    /// it. So nobody can open anything at any moment, and nobody is said to.
    #[tokio::test]
    async fn who_can_open_what_is_true_at_one_moment() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let (organization, app, member) = (a.organization, a.app, a.member.membership);
        let sql = "ALTER TABLE organizations DROP CONSTRAINT rules_can_be_met; DELETE FROM access";
        database.run(sql).await;
        let given = format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{organization}', '{app}', '{member}')"
        );
        let (by, of) = (Acting::operator(organization), Ref::Id(app));
        let everyone = OpeningFilter::default();
        for (shut, open) in [
            (
                format!("UPDATE apps SET disabled_at = now() WHERE id = '{app}'"),
                "UPDATE apps SET disabled_at = NULL".to_owned(),
            ),
            (
                format!(
                    "UPDATE organizations SET rules = '{{\"methods\": []}}' WHERE id = '{organization}'"
                ),
                "UPDATE organizations SET rules = '{}'".to_owned(),
            ),
        ] {
            for of_app in [true, false] {
                // A statement that a connection has run before waits with what it saw before the wait.
                let store = patient(&crate::testing::open(&database.url()).await);
                let mut other = database.superuser().await;
                let hold = "BEGIN; LOCK TABLE access IN ACCESS EXCLUSIVE MODE";
                other.execute(hold).await.unwrap();
                let asked = async {
                    if of_app {
                        let who = store.who_can_open(&by, &of, &everyone, page(), now());
                        let who = who.await.unwrap().items.into_iter();
                        who.filter(|one| one.opens.is_ok()).count()
                    } else {
                        let what = store.what_opens(&by, member, &everyone, page(), now());
                        let what = what.await.unwrap().items.into_iter();
                        what.filter(|one| one.opens.is_ok()).count()
                    }
                };
                let meanwhile = async {
                    database.until_one_waits().await;
                    let sql = format!("{shut}; {given}; COMMIT");
                    other.execute(sqlx::AssertSqlSafe(sql)).await.unwrap();
                };
                let (opens, ()) = tokio::join!(asked, meanwhile);
                assert_eq!(opens, 0, "{shut}, of the app: {of_app}");
                database.run("DELETE FROM access").await;
                database.run(open.clone()).await;
            }
        }
        // It would have been seen.
        database.run(given).await;
        let who = store.who_can_open(&by, &of, &everyone, page(), now());
        let who = who.await.unwrap().items;
        assert_eq!(who.iter().filter(|one| one.opens.is_ok()).count(), 1);
    }

    /// An organization that is shut by its own rules is changed in nothing until those are mended, and
    /// then in everything.
    #[tokio::test]
    async fn broken_rules_are_mended_first() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let operator = Acting::operator(a.organization);
        let title = SettingsChange {
            title: Some("Other".to_owned()),
            ..SettingsChange::default()
        };
        break_rules(&fixture, a, r#"{"methods": [], "idle_minutes": 5}"#).await;
        let refused = store.change_settings(&operator, None, &title).await;
        let first = failure(OrganizationFailure::RulesFirst);
        assert_eq!(refused, Err(first));
        // Everybody is told of the same thing when they ask who can open an app.
        let (app, everyone) = (Ref::Id(a.app), OpeningFilter::default());
        let who = store.who_can_open(&operator, &app, &everyone, page(), now());
        for one in who.await.unwrap().items {
            assert!(matches!(one.opens, Err(Reason::ProofMissing(_))));
        }
        // One of them does not mend them.
        let hours = RulesChange {
            longest_hours: Some(10),
            ..RulesChange::default()
        };
        let refused = store.change_rules(&operator, None, &hours, now()).await;
        assert!(refused.is_err());
        let mend = methods(&[Method::Passkey]);
        let mended = store.change_rules(&operator, None, &mend, now()).await;
        let mended = mended.unwrap().rules;
        assert_eq!((mended.idle_minutes, mended.fault()), (5, None));
        let changed = store.change_settings(&operator, None, &title).await;
        assert_eq!(changed.unwrap().organization.title, "Other");

        // Rules of a later version are not lost without a word.
        let later = r#"{"methods": ["passkey"], "only_from_the_office": true}"#;
        break_rules(&fixture, b, later).await;
        let operator = Acting::operator(b.organization);
        let refused = store.change_rules(&operator, None, &mend, now()).await;
        let unread = failure(OrganizationFailure::RulesUnread);
        assert_eq!(refused, Err(unread));
        let whole = RulesChange {
            methods: mend.methods,
            second_step: Some(true),
            idle_minutes: Some(60),
            longest_hours: Some(24),
        };
        let mended = store.change_rules(&operator, None, &whole, now()).await;
        assert_eq!(mended.unwrap().rules.fault(), None);
    }

    #[tokio::test]
    async fn a_change_is_for_the_version_that_was_read() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let name = |name: &str| SettingsChange {
            name: Some(name.to_owned()),
            ..SettingsChange::default()
        };
        let old = |now| Some(Error::from(Failure::VersionOld(now)));
        let taken = store.change_settings(&by, None, &name("org-b")).await;
        let refused = failure(OrganizationFailure::NameTaken);
        assert_eq!(taken, Err(refused));
        let changed = store.change_settings(&by, Some(1), &name("first")).await;
        let changed = changed.unwrap();
        let is = (changed.version, changed.organization.name.as_str());
        assert_eq!(is, (2, "first"));
        let late = store.change_settings(&by, Some(1), &name("second")).await;
        assert_eq!(late.err(), old(2));
        // The rules have the same version, and the same change twice is one.
        let hours = RulesChange {
            longest_hours: Some(24),
            ..RulesChange::default()
        };
        let late = store.change_rules(&by, Some(1), &hours, now()).await;
        assert_eq!(late.err(), old(2));
        for _ in 0..2 {
            let changed = store.change_rules(&by, None, &hours, now()).await;
            assert_eq!(changed.unwrap().version, 3);
        }

        let group = Ref::Id(a.group);
        let change = async |group: &Ref<GroupId>, version, id: Option<&str>| {
            let change = GroupChange {
                external_id: Some(id.map(str::to_owned)),
                ..GroupChange::default()
            };
            store.change_group(&by, group, version, &change).await
        };
        let first = store.group(&by, &group).await.unwrap().version;
        let changed = change(&group, Some(first), None).await.unwrap();
        assert_eq!((changed.version, changed.external_id), (first + 1, None));
        let late = change(&group, Some(first), Some("x")).await;
        assert_eq!(late.err(), old(first + 1));
        // What B calls a group is no concern of A's, and twice in A is.
        let theirs = change(&Ref::Id(b.group), None, None).await;
        assert_eq!(theirs, Err(missing(Thing::Group)));
        let again = change(&group, None, Some("staff-1")).await;
        assert!(again.is_ok());
        let new = hallkeep_core::NewGroup {
            name: "sales".to_owned(),
            title: "Sales".to_owned(),
            external_id: Some("staff-1".to_owned()),
        };
        let twice = store.add_group(&by, &new, None, now()).await;
        let refused = failure(OrganizationFailure::ExternalIdTaken);
        assert_eq!(twice, Err(refused));

        let (app, role) = (Ref::Id(a.app), Ref::Name("editor".to_owned()));
        let first = store.app_role(&by, &app, &role).await.unwrap().version;
        let titled = async |title: &str| {
            let change = AppRoleChange {
                title: Some(title.to_owned()),
                ..AppRoleChange::default()
            };
            let changed = store.change_app_role(&by, &app, &role, Some(first), &change);
            changed.await
        };
        assert_eq!(titled("Editor").await.unwrap().version, first + 1);
        assert_eq!(titled("Other").await.err(), old(first + 1));
        let late = store.remove_app_role(&by, &app, &role, Some(first)).await;
        assert_eq!(late.err(), old(first + 1));
    }

    /// Somebody else removed it meanwhile and made another one by the same name. Whoever read the first
    /// has never seen the second.
    #[tokio::test]
    async fn a_change_is_not_for_another_one_that_was_made_under_the_same_name() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let old = |now| Some(Error::from(Failure::VersionOld(now)));

        let (app, reviewer) = (Ref::Id(a.app), Ref::Name("reviewer".to_owned()));
        let mut versions = Vec::new();
        for _ in 0..2 {
            let new = role_named("reviewer");
            let made = store.add_app_role(&by, &app, &new, None, now()).await;
            versions.push(made.unwrap().into_inner().version);
            if versions.len() == 1 {
                let gone = store.remove_app_role(&by, &app, &reviewer, None).await;
                gone.unwrap();
            }
        }
        let (read, is) = (Some(versions[0]), versions[1]);
        let change = AppRoleChange {
            title: Some("Other".to_owned()),
            ..AppRoleChange::default()
        };
        let late = store.change_app_role(&by, &app, &reviewer, read, &change);
        assert_eq!(late.await.err(), old(is));
        let late = store.remove_app_role(&by, &app, &reviewer, read).await;
        assert_eq!(late.err(), old(is));

        let group = Ref::Name("sales".to_owned());
        let mut versions = Vec::new();
        for _ in 0..2 {
            let new = hallkeep_core::NewGroup {
                name: "sales".to_owned(),
                title: "Sales".to_owned(),
                external_id: None,
            };
            let made = store.add_group(&by, &new, None, now()).await;
            versions.push(made.unwrap().into_inner().version);
            if versions.len() == 1 {
                store.remove_group(&by, &group).await.unwrap();
            }
        }
        let change = GroupChange {
            title: Some("Other".to_owned()),
            ..GroupChange::default()
        };
        let late = store.change_group(&by, &group, Some(versions[0]), &change);
        assert_eq!(late.await.err(), old(versions[1]));
    }

    /// What was written since the fixture was made, as "organization kind actor title-of-app".
    async fn log(fixture: &Fixture) -> Vec<String> {
        let sql = "SELECT string_agg(o.name || ' ' || l.kind || ' ' || l.actor || ' '
                || coalesce(l.actor_name, '-') || ' ' || coalesce(l.key_id::text, 'no key'), E'\\n'
                ORDER BY l.id)
            FROM audit_log l JOIN organizations o ON o.id = l.organization_id
            WHERE l.kind LIKE 'app_%' AND l.kind NOT IN ('app_opened', 'app_added')";
        let all = fixture.database.value(sql).await;
        all.lines().map(str::to_owned).collect()
    }

    /// An app is opened by an offer that the other organization accepts, and either of the two closes it.
    /// Neither learns who or what did it on the other side.
    #[tokio::test]
    async fn an_app_is_open_to_another_organization_from_its_yes_until_either_ends_it() {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by_a, by_b) = (
            inside(store, a, &a.admin).await,
            agent(store, b, "ops", [9; 32]).await.0,
        );
        let (app, to) = (Ref::Id(a.app), Holder::Person(b.member.membership));
        let grant = async || {
            let given = store.grant(&by_b, &app, &to, None, None, now()).await;
            given.map(|made| made.into_inner().id)
        };
        let opens = async || {
            let (person, session) = (b.member.person, b.member.session);
            let through = Some(b.organization);
            let decided = decide_access(store, person, a.app, through, session, now()).await;
            matches!(decided.unwrap(), Decision::Granted(_))
        };
        let offer = async || {
            store
                .offer_app(&by_a, &app, b.organization, None, now())
                .await
        };

        assert_eq!(grant().await, Err(missing(Thing::App)));
        let offered = offer().await.unwrap().into_inner();
        let again = failure(OrganizationFailure::AlreadyOffered);
        assert_eq!(offer().await, Err(again));
        // Nothing comes of it before the answer, and only the one it is made to gives that.
        assert_eq!(grant().await, Err(missing(Thing::App)));
        let not_there = Err(missing(Thing::Offer));
        assert_eq!(store.accept_offer(&by_a, offered.id).await, not_there);
        let theirs = store.offers(&by_b, page()).await.unwrap().items;
        assert!(theirs.contains(&offered));
        assert_eq!(offered.owner_title, "Organization a");
        let served = store.served(&by_a, &app, page()).await.unwrap().items;
        let to_b = served.iter().find(|one| one.organization == b.organization);
        assert_eq!((to_b.unwrap().open, &to_b.unwrap().called), (false, &None));

        let opened = store.accept_offer(&by_b, offered.id).await.unwrap();
        assert_eq!(opened.owner_title.as_deref(), Some("Organization a"));
        assert_eq!(store.accept_offer(&by_b, offered.id).await, not_there);
        let served = store.served(&by_a, &app, page()).await.unwrap().items;
        let to_b = served.iter().find(|one| one.organization == b.organization);
        let called = Some(("org-b".to_owned(), "Organization b".to_owned()));
        assert_eq!((to_b.unwrap().open, &to_b.unwrap().called), (true, &called));
        let again = failure(OrganizationFailure::AlreadyOpen);
        assert_eq!(offer().await, Err(again));
        assert!(!opens().await);
        grant().await.unwrap();
        assert!(opens().await);
        // What was given there is not told to the owner of the app.
        let all = store.grants(&by_a, &GrantFilter::default(), page()).await;
        assert_eq!(all.unwrap().items.len(), 2);

        // The one it is open to gives it up.
        store.give_up_app(&by_b, a.app).await.unwrap();
        assert!(!opens().await);
        let gone = store.give_up_app(&by_b, a.app).await;
        assert_eq!(gone, Err(missing(Thing::App)));
        // Its own it closes in the other way.
        let own = store.give_up_app(&by_b, b.app).await;
        assert_eq!(own, Err(missing(Thing::App)));

        // And then the owner closes it, while people are signed in.
        let offered = offer().await.unwrap().into_inner();
        store.accept_offer(&by_b, offered.id).await.unwrap();
        grant().await.unwrap();
        assert!(opens().await);
        let closed = store.close_app(&by_a, &app, b.organization).await;
        assert!(closed.unwrap().open);
        assert!(!opens().await);
        let closed = store.close_app(&by_a, &app, b.organization).await;
        let refused = failure(OrganizationFailure::NotOpenThere);
        assert_eq!(closed, Err(refused));

        // An offer is taken back, and one is refused.
        let offered = offer().await.unwrap().into_inner();
        let back = store.close_app(&by_a, &app, b.organization).await;
        assert!(!back.unwrap().open);
        assert_eq!(store.accept_offer(&by_b, offered.id).await, not_there);
        let offered = offer().await.unwrap().into_inner();
        store.refuse_offer(&by_b, offered.id).await.unwrap();

        let nobody = store.offer_app(&by_a, &app, OrganizationId::new(), None, now());
        let refused = failure(OrganizationFailure::NobodyToOffer);
        assert_eq!(nobody.await, Err(refused));

        let key = "SELECT id FROM keys WHERE organization_id = (SELECT id FROM organizations
            WHERE name = 'org-b') ORDER BY created_at DESC LIMIT 1";
        let key = fixture.database.value(key).await;
        let in_a = |kind: &str| format!("org-a {kind} person admin no key");
        let in_b = |kind: &str| format!("org-b {kind} agent ops {key}");
        let told = |side: &str, kind: &str| format!("org-{side} {kind} system - no key");
        let (offered, answered, closed) = ("app_offered", "app_offer_answered", "app_closed_to");
        let expected = [
            in_a(offered),
            in_b(answered),
            told("a", answered),
            in_b(closed),
            told("a", closed),
            in_a(offered),
            in_b(answered),
            told("a", answered),
            in_a(closed),
            told("b", closed),
            in_a(offered),
            in_a(closed),
            in_a(offered),
            in_b(answered),
            told("a", answered),
        ];
        assert_eq!(log(&fixture).await, expected);
    }

    /// Whoever offers an app cannot answer for the other side, although they can see the offer. What
    /// takes it out refuses as well, so this asks the query alone.
    #[tokio::test]
    async fn an_offer_is_found_only_by_the_organization_it_is_made_to() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by_a, app) = (inside(store, a, &a.admin).await, Ref::Id(a.app));
        let made = store.offer_app(&by_a, &app, b.organization, None, now());
        let id = made.await.unwrap().into_inner().id;
        let mut tx = store
            .begin(InOrganization::from(a.organization))
            .await
            .unwrap();
        assert_eq!(tx.own_offer(id).await.map(|offer| offer.id), Ok(id));
        let found = tx.offer(id).await.map(|offered| offered.offer.id);
        assert_eq!(found, Err(missing(Thing::Offer)));
        let mut tx = tx.in_organization(b.organization).await.unwrap();
        let found = tx.offer(id).await.map(|offered| offered.offer.id);
        assert_eq!(found, Ok(id));
        assert_eq!(tx.own_offer(id).await, Err(missing(Thing::Offer)));
    }

    /// A no holds for a day, for whatever the one that offered has, also when the offer that it was given
    /// to is long gone, and only between those two.
    #[tokio::test]
    async fn whoever_was_refused_offers_nothing_there_for_a_day() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by_a = inside(store, a, &a.admin).await;
        let by_b = inside(store, b, &b.admin).await;
        let app = Ref::Id(a.app);
        let offer = async |app: &Ref<AppId>, at: OffsetDateTime| {
            let made = store.offer_app(&by_a, app, b.organization, None, at).await;
            made.map(|made| made.into_inner().id)
        };
        // A yes holds nothing up.
        let id = offer(&app, now()).await.unwrap();
        store.accept_offer(&by_b, id).await.unwrap();
        store.give_up_app(&by_b, a.app).await.unwrap();

        let id = offer(&app, now()).await.unwrap();
        store.refuse_offer(&by_b, id).await.unwrap();
        let until = match offer(&app, now()).await {
            Err(Error::Management(Failure::Organization(
                OrganizationFailure::OfferRefusedLately(until),
            ))) => until,
            other => panic!("{other:?}"),
        };
        let left = until - now();
        assert!(
            left > Duration::hours(23) && left <= Duration::DAY,
            "{left}"
        );
        let early = offer(&app, until - Duration::MICROSECOND).await;
        let refused = failure(OrganizationFailure::OfferRefusedLately(until));
        assert_eq!(early, Err(refused));

        // Nor another app. The same one to someone else, or something of the one that refused, goes.
        let other = AppId::new();
        let sql = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{other}', '{}', id, 'other', 'Other' FROM issuers LIMIT 1;
            INSERT INTO organizations (id, name, title) VALUES (gen_random_uuid(), 'org-c', 'C')",
            a.organization
        );
        fixture.database.run(sql).await;
        let refused = Err(failure(OrganizationFailure::OfferRefusedLately(until)));
        assert_eq!(offer(&Ref::Id(other), now()).await, refused);
        let c = "SELECT id FROM organizations WHERE name = 'org-c'";
        let c = fixture.database.value(c).await.parse().unwrap();
        let to_c = store.offer_app(&by_a, &app, OrganizationId::from_uuid(c), None, now());
        to_c.await.unwrap();
        let of_b = Ref::Id(b.app);
        let back = store.offer_app(&by_b, &of_b, a.organization, None, now());
        back.await.unwrap();

        offer(&app, until).await.unwrap();
        offer(&Ref::Id(other), until).await.unwrap();
    }

    async fn refused_from(
        store: &Store,
        by: &Acting,
        app: &Ref<AppId>,
        to: OrganizationId,
    ) -> Option<OffsetDateTime> {
        match store.offer_app(by, app, to, None, now()).await {
            Ok(_) => None,
            Err(Error::Management(Failure::Organization(
                OrganizationFailure::OfferRefusedLately(until),
            ))) => Some(until),
            Err(other) => panic!("{other:?}"),
        }
    }

    /// Whoever offers could take an offer back just before it is refused and make it again, and no day without
    /// offers would begin. So a no to one that was taken back a short while ago counts.
    #[tokio::test]
    async fn a_no_to_an_offer_that_was_just_taken_back_counts() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by_a = inside(store, a, &a.admin).await;
        let by_b = inside(store, b, &b.admin).await;
        let app = Ref::Id(a.app);
        let offer = async || {
            let made = store.offer_app(&by_a, &app, b.organization, None, now());
            made.await.unwrap().into_inner().id
        };
        let take_back = async || {
            let closed = store.close_app(&by_a, &app, b.organization).await;
            closed.unwrap();
        };
        let not_found = Err(missing(Thing::Offer));

        let seen = offer().await;
        take_back().await;
        let again = offer().await;
        assert_ne!(seen, again);
        let accepted = store.accept_offer(&by_b, seen).await.map(drop);
        assert_eq!(accepted, not_found);
        // Whoever made it has no answer to give to it, and nor has anybody else.
        let own = store.refuse_offer(&by_a, seen).await.map(drop);
        assert_eq!(own, not_found);
        let refused = store.refuse_offer(&by_b, seen).await.unwrap();
        assert_eq!(refused.id, seen);
        // The one that was made again goes with it, and the day begins.
        let waiting = store.offers(&by_b, page()).await.unwrap().items;
        assert!(waiting.iter().all(|one| one.id != again), "{waiting:?}");
        let until = refused_from(store, &by_a, &app, b.organization).await;
        assert!(until.is_some());
        let twice = store.refuse_offer(&by_b, seen).await.map(drop);
        assert_eq!(twice, not_found);
        let answered = "SELECT string_agg(concat_ws(' ', o.name, l.details ->> 'accepted'), ', '
            ORDER BY o.name, l.at)
            FROM audit_log l JOIN organizations o ON o.id = l.organization_id
            WHERE l.kind = 'app_offer_answered'";
        assert_eq!(
            fixture.database.value(answered).await,
            "org-a false, org-a false, org-b false, org-b false"
        );
    }

    /// One that was taken back a day ago is gone for good, and upkeep forgets it.
    #[tokio::test]
    async fn a_no_to_an_offer_that_was_taken_back_long_ago_counts_no_more() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by_a = inside(store, a, &a.admin).await;
        let by_b = inside(store, b, &b.admin).await;
        let app = Ref::Id(a.app);
        let made = store.offer_app(&by_a, &app, b.organization, None, now());
        let seen = made.await.unwrap().into_inner().id;
        store.close_app(&by_a, &app, b.organization).await.unwrap();
        let kept = format!(
            "SELECT count(*) FROM offers_taken_back WHERE id = '{}'",
            seen.as_uuid()
        );
        store.remove_expired().await.unwrap();
        assert_eq!(fixture.database.value(&kept).await, "1");
        let aged = "UPDATE offers_taken_back SET taken_at = taken_at - interval '1 day'";
        fixture.database.run(aged).await;
        let refused = store.refuse_offer(&by_b, seen).await.map(drop);
        assert_eq!(refused, Err(missing(Thing::Offer)));
        assert_eq!(refused_from(store, &by_a, &app, b.organization).await, None);
        store.remove_expired().await.unwrap();
        assert_eq!(fixture.database.value(&kept).await, "0");
    }

    /// Removing the app takes its offers back too.
    #[tokio::test]
    async fn a_no_counts_when_the_app_of_the_offer_was_removed() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by_a = inside(store, a, &a.admin).await;
        let by_b = inside(store, b, &b.admin).await;
        let other = Ref::Id(another_app(&fixture, a.organization, "other").await);
        let app = Ref::Id(a.app);
        let made = store.offer_app(&by_a, &app, b.organization, None, now());
        let seen = made.await.unwrap().into_inner().id;
        store.remove_app(&by_a, &app, None).await.unwrap();
        let refused = store.refuse_offer(&by_b, seen).await.unwrap();
        assert_eq!(refused.app_title, "Wiki");
        let until = refused_from(store, &by_a, &other, b.organization).await;
        assert!(until.is_some());
    }

    /// Whoever takes an offer back at the moment that it is refused does not slip past the no either.
    #[tokio::test]
    async fn no_offer_is_taken_back_past_a_refusal_that_is_under_way() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by_a = Acting::operator(a.organization);
        let by_b = Acting::operator(b.organization);
        let app = Ref::Id(a.app);
        let made = store.offer_app(&by_a, &app, b.organization, None, now());
        let seen = made.await.unwrap().into_inner().id;
        let mut owner = store
            .begin(InOrganization::from(a.organization))
            .await
            .unwrap();
        owner.withdraw(a.app, b.organization).await.unwrap();
        let commits = async {
            fixture.database.until_one_waits().await;
            owner.commit().await.unwrap();
        };
        let (refused, ()) = tokio::join!(store.refuse_offer(&by_b, seen), commits);
        assert_eq!(refused.unwrap().id, seen);
        let until = refused_from(store, &by_a, &app, b.organization).await;
        assert!(until.is_some());
    }

    /// Another app of an organization that is there.
    async fn another_app(fixture: &Fixture, of: OrganizationId, name: &str) -> AppId {
        let id = AppId::new();
        let sql = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{id}', '{of}', id, '{name}', 'Title of {name}' FROM issuers LIMIT 1"
        );
        fixture.database.run(sql).await;
        id
    }

    /// Several organizations could fill another's list and fill it again after each no. So with one of
    /// its offers all that waits of an organization is refused, and each of them is in both logs.
    #[tokio::test]
    async fn a_no_is_for_all_that_an_organization_offers() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let c = OrganizationId::new();
        let sql =
            format!("INSERT INTO organizations (id, name, title) VALUES ('{c}', 'org-c', 'C')");
        fixture.database.run(sql).await;
        let mut offered = Vec::new();
        for (from, name) in [
            (a.organization, "one"),
            (a.organization, "two"),
            (c, "of-c"),
        ] {
            let app = Ref::Id(another_app(&fixture, from, name).await);
            let by = Acting::operator(from);
            let made = store.offer_app(&by, &app, b.organization, None, now());
            offered.push(made.await.unwrap().into_inner().id);
        }
        // To someone else it still waits.
        let (by_a, by_b) = (
            Acting::operator(a.organization),
            inside(store, b, &b.admin).await,
        );
        let one = Ref::Name("one".to_owned());
        let to_c = store.offer_app(&by_a, &one, c, None, now()).await.unwrap();
        // What an organization offers to itself is one by one.
        let own = Ref::Id(b.app);
        store.close_app(&by_b, &own, b.organization).await.unwrap();
        let own = store.offer_app(&by_b, &own, b.organization, None, now());
        let own = own.await.unwrap().into_inner().id;

        let refused = store.refuse_offer(&by_b, offered[0]).await.unwrap();
        assert_eq!(refused.id, offered[0]);
        let left = store.offers(&by_b, page()).await.unwrap().items;
        let mut left: Vec<_> = left.iter().map(|offer| offer.id).collect();
        left.sort();
        let mut expected = vec![offered[2], own];
        expected.sort();
        assert_eq!(left, expected);
        let second = Ref::Id(another_app(&fixture, b.organization, "second").await);
        let second = store.offer_app(&by_b, &second, b.organization, None, now());
        let second = second.await.unwrap().into_inner().id;
        store.refuse_offer(&by_b, own).await.unwrap();
        let left = store.offers(&by_b, page()).await.unwrap().items;
        assert!(left.iter().any(|offer| offer.id == second), "its own");
        let by_c = Acting::operator(c);
        let left = store.offers(&by_c, page()).await.unwrap().items;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, to_c.into_inner().id);

        let answered = "SELECT string_agg(concat_ws(' ', o.name, l.details -> 'app' ->> 'title',
                l.details ->> 'accepted'), ', ' ORDER BY o.name, l.details -> 'app' ->> 'title')
            FROM audit_log l JOIN organizations o ON o.id = l.organization_id
            WHERE l.kind = 'app_offer_answered'
                AND l.details -> 'app' ->> 'title' LIKE 'Title of %'";
        assert_eq!(
            fixture.database.value(answered).await,
            "org-a Title of one false, org-a Title of two false, \
            org-b Title of one false, org-b Title of two false"
        );
    }

    /// Whoever offers something while it is being refused does not slip past the no, and nor does an
    /// offer that is saved while the refusal waits.
    #[tokio::test]
    async fn no_offer_slips_in_beside_a_refusal() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by_a, by_b) = (
            Acting::operator(a.organization),
            Acting::operator(b.organization),
        );
        let hold = format!(
            "BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('offers to ' || '{}', 0))",
            b.organization
        );
        let mut other = fixture.database.superuser().await;
        let app = Ref::Id(a.app);
        let offered = store.offer_app(&by_a, &app, b.organization, None, now());
        let offered = offered.await.unwrap().into_inner().id;
        let late = another_app(&fixture, a.organization, "late").await;

        other
            .execute(sqlx::AssertSqlSafe(hold.clone()))
            .await
            .unwrap();
        let saved = async {
            fixture.database.until_one_waits().await;
            let sql = format!(
                "INSERT INTO app_offers (organization_id, app_id, served_organization_id, app_title,
                    organization_title) VALUES ('{}', '{late}', '{}', 'Late', 'A'); COMMIT",
                a.organization, b.organization
            );
            other.execute(sqlx::AssertSqlSafe(sql)).await.unwrap();
        };
        let (refused, ()) = tokio::join!(store.refuse_offer(&by_b, offered), saved);
        refused.unwrap();
        let waiting = format!(
            "SELECT count(*) FROM app_offers WHERE organization_id = '{}'
                AND served_organization_id = '{}'",
            a.organization, b.organization
        );
        assert_eq!(fixture.database.value(waiting).await, "0");

        // The same no, a moment later than whoever offers begins.
        let gone = "ALTER TABLE audit_log DISABLE TRIGGER USER; DELETE FROM audit_log;
            ALTER TABLE audit_log ENABLE TRIGGER USER";
        fixture.database.run(gone).await;
        other.execute(sqlx::AssertSqlSafe(hold)).await.unwrap();
        let refused = async {
            fixture.database.until_one_waits().await;
            let sql = format!(
                r#"INSERT INTO audit_log (id, organization_id, kind, actor, details)
                    VALUES (gen_random_uuid(), '{}', 'app_offer_answered', 'system',
                        '{{"app": {{"id": "{}"}}, "by": {{"id": "{}"}}, "accepted": false}}'); COMMIT"#,
                a.organization, a.app, b.organization
            );
            other.execute(sqlx::AssertSqlSafe(sql)).await.unwrap();
        };
        let app = Ref::Id(late);
        let made = store.offer_app(&by_a, &app, b.organization, None, now());
        let (made, ()) = tokio::join!(made, refused);
        assert!(
            matches!(
                made,
                Err(Error::Management(Failure::Organization(
                    OrganizationFailure::OfferRefusedLately(_)
                )))
            ),
            "{made:?}"
        );
    }

    /// Nobody can fill the list of another organization, alone or with others, also when they all offer
    /// at once. Taking one back makes room.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn only_so_many_offers_wait_at_an_organization() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by_a = inside(store, a, &a.admin).await;
        let app = Ref::Id(a.app);
        // Offers of as many apps, each made for this, from an organization that is there.
        let fill = async |from: OrganizationId, count: i64| {
            let sql = format!(
                "WITH new AS (
                    INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT gen_random_uuid(), '{from}', (SELECT id FROM issuers LIMIT 1),
                        'app-' || substr(gen_random_uuid()::text, 1, 13), 'App'
                    FROM generate_series(1, {count}) RETURNING id)
                INSERT INTO app_offers (organization_id, app_id, served_organization_id, app_title,
                    organization_title) SELECT '{from}', id, '{}', 'App', 'Someone' FROM new",
                b.organization
            );
            fixture.database.run(sql).await;
        };
        let waiting = format!(
            "SELECT count(*) FROM app_offers WHERE served_organization_id = '{}'",
            b.organization
        );
        let clear = format!(
            "DELETE FROM app_offers WHERE served_organization_id = '{}'",
            b.organization
        );
        let offer = || store.offer_app(&by_a, &app, b.organization, None, now());
        let to_one = failure(OrganizationFailure::TooManyOffersToOne);
        let there = failure(OrganizationFailure::TooManyOffersThere);

        fixture.database.run(clear.clone()).await;
        fill(a.organization, OFFERS_TO_ONE).await;
        assert_eq!(offer().await.map(drop), Err(to_one));
        // To the organization itself any number goes, and what waits elsewhere does not count.
        let close = store.close_app(&by_a, &app, a.organization).await;
        assert!(close.unwrap().open);
        let own = store.offer_app(&by_a, &app, a.organization, None, now());
        own.await.unwrap();
        let one = format!(
            "DELETE FROM app_offers WHERE id = (SELECT id FROM app_offers
                WHERE served_organization_id = '{}' LIMIT 1)",
            b.organization
        );
        fixture.database.run(one).await;
        offer().await.unwrap();

        // Others fill it, all but one place, and two want that at the same moment.
        for _ in 0..10 {
            fixture.database.run(clear.clone()).await;
            let (c, d) = (OrganizationId::new(), OrganizationId::new());
            let app_of_d = AppId::new();
            let sql = format!(
                "INSERT INTO organizations (id, name, title) VALUES
                    ('{c}', 'c-' || substr('{c}', 25), 'C'), ('{d}', 'd-' || substr('{d}', 25), 'D');
                INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT '{app_of_d}', '{d}', id, 'wiki', 'Wiki' FROM issuers LIMIT 1"
            );
            fixture.database.run(sql).await;
            fill(c, OFFERS_WAITING - 1).await;
            let by_d = Acting::operator(d);
            let app_of_d = Ref::Id(app_of_d);
            let of_d = store.offer_app(&by_d, &app_of_d, b.organization, None, now());
            let (one, other) = tokio::join!(offer(), of_d);
            let refused = [one.map(drop), other.map(drop)];
            let refused: Vec<_> = refused.into_iter().filter_map(Result::err).collect();
            assert_eq!(refused, std::slice::from_ref(&there));
            let now_there = fixture.database.value(waiting.clone()).await;
            assert_eq!(now_there, OFFERS_WAITING.to_string());
        }
    }

    /// One takes the offer back while the other accepts it. In the end the app is closed, or it is open
    /// and the one who took it back was told so, never open without anyone knowing.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_offer_that_is_taken_back_and_accepted_at_once_ends_closed() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by_a = inside(store, a, &a.admin).await;
        let by_b = inside(store, b, &b.admin).await;
        let app = Ref::Id(a.app);
        let open = format!(
            "SELECT count(*) FROM app_organizations WHERE app_id = '{}' AND served_organization_id = '{}'",
            a.app, b.organization
        );
        let mut accepted_first = 0;
        for _ in 0..25 {
            let offer = store.offer_app(&by_a, &app, b.organization, None, now());
            let offer = offer.await.unwrap().into_inner().id;
            let (accepted, closed) = tokio::join!(
                store.accept_offer(&by_b, offer),
                store.close_app(&by_a, &app, b.organization)
            );
            match (accepted, closed) {
                (Ok(_), Ok(was)) => accepted_first += i32::from(was.open),
                (Err(refused), Ok(_)) => assert_eq!(refused, missing(Thing::Offer)),
                other => panic!("{other:?}"),
            }
            assert_eq!(fixture.database.value(open.clone()).await, "0");
        }
        println!("accepted before it was closed: {accepted_first} of 25");
    }

    /// What goes with a role or an app in another organization is in the log there.
    #[tokio::test]
    async fn an_organization_is_told_what_the_owner_of_an_app_takes_from_its_people() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        let (by_a, by_b) = (
            inside(store, a, &a.admin).await,
            inside(store, b, &b.admin).await,
        );
        let app = Ref::Id(a.app);
        let editor = Ref::Name("editor".to_owned());
        // B gives a role of A's app, and changes none.
        let to = Holder::Group(Ref::Id(b.group));
        let given = store.grant(&by_b, &app, &to, Some(&editor), None, now());
        let given = given.await.unwrap().into_inner();
        assert_eq!(given.role.as_deref(), Some("editor"));
        let roles = store.app_roles(&by_b, &app, page()).await.unwrap().items;
        assert_eq!((roles.len(), roles[0].grants), (1, 1), "its own grants");
        let viewer = role_named("viewer");
        let add = store.add_app_role(&by_b, &app, &viewer, None, now()).await;
        assert_eq!(add, Err(missing(Thing::App)));
        let change = AppRoleChange::default();
        let change = store.change_app_role(&by_b, &app, &editor, None, &change);
        assert_eq!(change.await, Err(missing(Thing::App)));
        let remove = store.remove_app_role(&by_b, &app, &editor, None).await;
        assert_eq!(remove, Err(missing(Thing::App)));
        // A role of another app does not fit.
        let other = Ref::Id(b.app_role);
        let wrong = store.grant(&by_b, &app, &to, Some(&other), None, now());
        assert_eq!(wrong.await, Err(missing(Thing::Role)));

        store
            .remove_app_role(&by_a, &app, &editor, None)
            .await
            .unwrap();
        let left = format!("SELECT count(*) FROM access WHERE app_id = '{}'", a.app);
        assert_eq!(fixture.database.value(left).await, "0");
        // Nobody there has access now, so neither a role nor the app itself takes anything from them.
        let turn = async |enabled: bool| {
            let change = AppChange {
                enabled: Some(enabled),
                ..AppChange::default()
            };
            let turned = store.change_app(&by_a, &app, None, &change, now()).await;
            assert_eq!(turned.unwrap().enabled, enabled);
        };
        let add = store.add_app_role(&by_a, &app, &viewer, None, now()).await;
        let viewer = Ref::Id(add.unwrap().into_inner().id);
        turn(false).await;
        turn(true).await;
        // With access, but not by this role, the app is what they lose, once for each time.
        let given = store.grant(&by_b, &app, &to, None, None, now()).await;
        given.unwrap();
        let removed = store.remove_app_role(&by_a, &app, &viewer, None).await;
        removed.unwrap();
        // What takes nothing from them is not told there.
        let change = AppChange {
            title: Some("Other".to_owned()),
            ..AppChange::default()
        };
        let renamed = store.change_app(&by_a, &app, None, &change, now()).await;
        assert_eq!(renamed.unwrap().title, "Other");
        turn(false).await;
        turn(false).await;
        turn(true).await;
        store.remove_app(&by_a, &app, None).await.unwrap();
        let mut told = log(&fixture).await;
        told.retain(|line| line.starts_with("org-b"));
        let system = |kind: &str| format!("org-b {kind} system - no key");
        // That it was off, and that it was on again.
        let kinds = [
            "app_role_removed",
            "app_changed",
            "app_changed",
            "app_closed_to",
        ];
        let expected = kinds.map(system);
        assert_eq!(told, expected);
    }

    /// Another organization gives access with a role at the moment that the role is removed. It loses that
    /// again, and its log says so.
    #[tokio::test]
    async fn access_given_with_a_role_while_it_is_removed_is_told_of() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        let by = inside(store, a, &a.admin).await;
        let (app, editor) = (Ref::Id(a.app), Ref::Id(a.app_role));
        let mut gives = fixture.database.superuser().await;
        let given = format!(
            "BEGIN; INSERT INTO access (id, organization_id, app_id, group_id, role_id)
            VALUES (gen_random_uuid(), '{}', '{}', '{}', '{}')",
            b.organization, a.app, b.group, a.app_role
        );
        gives.execute(sqlx::AssertSqlSafe(given)).await.unwrap();
        let saved = async {
            fixture.database.until_one_waits().await;
            gives.execute("COMMIT").await.unwrap();
        };
        let removed = store.remove_app_role(&by, &app, &editor, None);
        let (removed, ()) = tokio::join!(removed, saved);
        removed.unwrap();
        let mut told = log(&fixture).await;
        told.retain(|line| line.starts_with("org-b"));
        assert_eq!(told, ["org-b app_role_removed system - no key"]);
    }

    /// Two organizations can each open an app with the same short name to a third. Which of them was
    /// meant is not guessed, or people would be let into the wrong one.
    #[tokio::test]
    async fn a_short_name_that_several_opened_apps_have_is_not_guessed_at() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, b, &b.admin).await;
        let (c, group) = (OrganizationId::new(), Holder::Group(Ref::Id(b.group)));
        let of_c = format!(
            "INSERT INTO organizations (id, name, title) VALUES ('{c}', 'org-c', 'Organization c')"
        );
        fixture.database.run(of_c).await;
        let shared = Ref::Name("shared".to_owned());
        let app_of = async |owner: OrganizationId| {
            let id = AppId::new();
            let sql = format!(
                "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT '{id}', '{owner}', id, 'shared', 'Shared' FROM issuers LIMIT 1;
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                    VALUES ('{owner}', '{id}', '{}')",
                b.organization
            );
            fixture.database.run(sql).await;
            id
        };
        let found = async |app: &Ref<AppId>| store.app_here(&by, app).await.map(|app| app.id);

        let of_a = app_of(a.organization).await;
        assert_eq!(found(&shared).await, Ok(of_a));
        let of_c = app_of(c).await;
        let several = failure(OrganizationFailure::SeveralApps);
        assert_eq!(found(&shared).await, Err(several.clone()));
        let given = store.grant(&by, &shared, &group, None, None, now()).await;
        assert_eq!(given.map(drop), Err(several));
        for id in [of_a, of_c] {
            assert_eq!(found(&Ref::Id(id)).await, Ok(id));
        }
        // One of its own goes before all of them.
        let own = app_of(b.organization).await;
        assert_eq!(found(&shared).await, Ok(own));
    }

    /// Numbers that look random and are the same each time.
    struct Random(u64);

    impl Random {
        fn below(&mut self, end: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % end
        }
    }

    /// Fills both organizations with people, groups, apps and access without any plan.
    async fn at_random(fixture: &Fixture, random: &mut Random) {
        let (a, b) = (fixture.a.organization, fixture.b.organization);
        let people = 25 + random.below(15);
        // The rules of each, of which some can be met by nobody and one cannot be read.
        let rules = [
            "{}",
            r#"{"methods": ["outside_login"]}"#,
            r#"{"methods": ["password"], "second_step": false, "idle_minutes": 1}"#,
            r#"{"methods": ["email_code"], "longest_hours": 1}"#,
            r#"{"methods": []}"#,
            r#"{"idle_minutes": 0}"#,
            r#"{"longest_hours": 0}"#,
            r#"{"only_from_the_office": true}"#,
        ];
        for side in [&fixture.a, &fixture.b] {
            // Mostly some that can be met.
            let at = random.below(12).min(11) % 12;
            let rules = rules.get(usize::try_from(at).unwrap()).unwrap_or(&"{}");
            break_rules(fixture, side, rules).await;
        }
        let sql = format!(
            "SELECT setseed({seed});
            CREATE TEMP TABLE new_people AS
                SELECT gen_random_uuid() AS id, gen_random_uuid() AS session, n
                FROM generate_series(1, {people}) n;
            INSERT INTO people (id, name) SELECT id, 'Person ' || n FROM new_people;
            INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                SELECT session, id, sha256(convert_to(session::text, 'UTF8')), now() + interval '1 day'
                FROM new_people;
            INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                    outside_login_id, outside_edition)
                SELECT gen_random_uuid(), session, p.id, m.method, m.organization, now(), m.login, m.edition
                FROM new_people p, (
                    SELECT unnest(ARRAY['passkey', 'password', 'email_code', 'totp']) AS method,
                        NULL::uuid AS organization, NULL::uuid AS login, NULL::uuid AS edition
                    UNION ALL SELECT 'outside_login', organization_id, login_id, edition FROM outside_editions) m;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), o::uuid, p.id, 'Person ' || n, 'p' || n || '@example.com'
                FROM new_people p, unnest(ARRAY['{a}', '{b}']) o WHERE random() < 0.8;
            INSERT INTO groups (id, organization_id, name, title)
                SELECT gen_random_uuid(), o::uuid, 'group-' || substr(gen_random_uuid()::text, 1, 8), 'Group'
                FROM unnest(ARRAY['{a}', '{b}']) o, generate_series(1, 5);
            INSERT INTO group_members (organization_id, group_id, membership_id)
                SELECT g.organization_id, g.id, m.id
                FROM groups g JOIN memberships m ON m.organization_id = g.organization_id
                WHERE m.ended_at IS NULL AND random() < 0.25 ON CONFLICT DO NOTHING;
            INSERT INTO apps (id, organization_id, issuer_id, name, title, disabled_at)
                SELECT gen_random_uuid(), o::uuid, (SELECT id FROM issuers LIMIT 1),
                    'app-' || substr(gen_random_uuid()::text, 1, 8), 'App',
                    CASE WHEN random() < 0.15 THEN now() END
                FROM unnest(ARRAY['{a}', '{b}']) o, generate_series(1, 5);
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT p.organization_id, p.id, o::uuid FROM apps p, unnest(ARRAY['{a}', '{b}']) o
                WHERE random() < CASE WHEN o::uuid = p.organization_id THEN 0.85 ELSE 0.4 END
                ON CONFLICT DO NOTHING;
            INSERT INTO roles (id, organization_id, app_id, key, title)
                SELECT gen_random_uuid(), p.organization_id, p.id, k, k
                FROM apps p, unnest(ARRAY['reader', 'writer']) k ON CONFLICT DO NOTHING;
            INSERT INTO access (id, organization_id, app_id, role_id, membership_id)
                SELECT gen_random_uuid(), m.organization_id, s.app_id,
                    (SELECT r.id FROM roles r WHERE r.app_id = s.app_id AND m.id IS NOT NULL
                        ORDER BY random() LIMIT (random() * 1.5)::int), m.id
                FROM app_organizations s JOIN memberships m
                    ON m.organization_id = s.served_organization_id
                WHERE m.ended_at IS NULL AND random() < 0.2 ON CONFLICT DO NOTHING;
            INSERT INTO access (id, organization_id, app_id, role_id, group_id)
                SELECT gen_random_uuid(), g.organization_id, s.app_id,
                    (SELECT r.id FROM roles r WHERE r.app_id = s.app_id AND g.id IS NOT NULL
                        ORDER BY random() LIMIT (random() * 1.5)::int), g.id
                FROM app_organizations s JOIN groups g ON g.organization_id = s.served_organization_id
                WHERE random() < 0.25 ON CONFLICT DO NOTHING;
            UPDATE memberships SET ended_at = now() WHERE ended_at IS NULL AND random() < 0.1;
            DROP TABLE new_people",
            seed = f64::from(u32::try_from(random.below(1000)).unwrap()) / 1000.0,
        );
        fixture.database.run(sql).await;
    }

    /// With one too few, just enough and one too many for the page.
    #[test]
    fn a_page_says_whether_there_is_more_after_it() {
        let filter = OpeningFilter {
            opens: Some(true),
            ..OpeningFilter::default()
        };
        for there in 0..5 {
            let mut found = Found::new(&filter, 2);
            for one in 0..there {
                found.look_at(one, Ok(BTreeSet::new()), Vec::new());
                found.look_at(one, Err(Reason::NoAccess), Vec::new());
            }
            let page = found.listed();
            let items: Vec<_> = page.items.iter().map(|one| one.what).collect();
            let expected: Vec<_> = (0..there.min(2)).collect();
            assert_eq!((items, page.more), (expected, there > 2), "{there}");
        }
    }

    /// The whole of a list, a few at a time.
    async fn all<T, F>(
        limit: u16,
        id: fn(&T) -> Uuid,
        list: impl Fn(Option<Uuid>, u16) -> F,
    ) -> Vec<T>
    where
        F: Future<Output = Result<Listed<T>>>,
    {
        let (mut all, mut after) = (Vec::new(), None);
        loop {
            let some = list(after, limit).await.unwrap();
            assert!(some.items.len() <= limit.into());
            after = some.items.last().map(id);
            all.extend(some.items);
            if !some.more {
                return all;
            }
            assert!(all.len() < 10_000, "the list never ends");
        }
    }

    /// Who can open an app, and what someone can open, are what a sign-in would say, for everyone and
    /// every app of organizations that were put together at random.
    #[tokio::test]
    async fn who_can_open_an_app_never_differs_from_the_decision() {
        let mut random = Random(0x5eed_1e55_0bad_cafe);
        let (mut opened, mut refused) = (0, std::collections::BTreeMap::new());
        for _ in 0..4 {
            let fixture = Fixture::create().await;
            let store = &fixture.store;
            at_random(&fixture, &mut random).await;
            for side in [&fixture.a, &fixture.b] {
                let by = Acting::operator(side.organization);
                let everyone = OpeningFilter {
                    ended: true,
                    ..OpeningFilter::default()
                };
                let apps = format!(
                    "SELECT string_agg(DISTINCT p.id::text, ' ') FROM apps p
                    LEFT JOIN app_organizations s ON s.app_id = p.id
                    WHERE '{0}' IN (p.organization_id, s.served_organization_id)",
                    side.organization
                );
                let sessions = format!(
                    "SELECT string_agg(m.id || ' ' || m.person_id || ' ' || s.id, E'\\n')
                    FROM memberships m JOIN sessions s ON s.person_id = m.person_id
                    WHERE m.organization_id = '{}' AND m.address LIKE 'p%@example.com'",
                    side.organization
                );
                let sessions = fixture.database.value(sessions).await;
                let mut table = std::collections::BTreeMap::new();
                for app in fixture.database.value(apps).await.split(' ') {
                    let app = AppId::from_uuid(app.parse().unwrap());
                    let limit = u16::try_from(1 + random.below(30)).unwrap();
                    let (of, by, everyone) = (&Ref::Id(app), &by, &everyone);
                    let list = |after: Option<Uuid>, limit| {
                        let after = after.map(MembershipId::from_uuid);
                        store.who_can_open(by, of, everyone, Page { after, limit }, now())
                    };
                    let who = all(limit, |one| one.what.id.as_uuid(), list).await;
                    for one in who {
                        let mut grants = one.grants;
                        grants.sort_by_key(|given| given.id);
                        table.insert((one.what.id, app), (one.opens, grants));
                    }
                }
                for line in sessions.lines() {
                    let ids: Vec<Uuid> = line.split(' ').map(|id| id.parse().unwrap()).collect();
                    let member = MembershipId::from_uuid(ids[0]);
                    let person = PersonId::from_uuid(ids[1]);
                    let session = hallkeep_core::SessionId::from_uuid(ids[2]);
                    let limit = u16::try_from(1 + random.below(5)).unwrap();
                    let (by, everyone) = (&by, &everyone);
                    let list = |after: Option<Uuid>, limit| {
                        let after = after.map(AppId::from_uuid);
                        store.what_opens(by, member, everyone, Page { after, limit }, now())
                    };
                    let what = all(limit, |one| one.what.id.as_uuid(), list).await;
                    assert_eq!(
                        what.len(),
                        table.keys().filter(|(id, _)| *id == member).count()
                    );
                    for one in what {
                        let through = Some(side.organization);
                        let app = one.what.id;
                        let decided =
                            decide_access(store, person, app, through, session, now()).await;
                        let decided = match decided.unwrap() {
                            Decision::Granted(granted) => Ok(granted.roles().clone()),
                            Decision::Refused(refused) => Err(refused.reason),
                            Decision::Choose(_) => panic!("they chose"),
                        };
                        match &decided {
                            Ok(_) => opened += 1,
                            Err(reason) => *refused.entry(reason.code()).or_insert(0) += 1,
                        }
                        // The two lists ask in two ways for what was given.
                        let mut grants = one.grants.clone();
                        grants.sort_by_key(|given| given.id);
                        let in_table = table.remove(&(member, app));
                        assert_eq!(in_table, Some((decided.clone(), grants)));
                        assert_eq!(one.opens, decided, "{member} {app}");
                        // The grants are those that let them in.
                        if let Ok(roles) = decided {
                            let given = one.grants.iter().filter_map(|given| given.role.clone());
                            assert_eq!(given.collect::<BTreeSet<_>>(), roles);
                            assert!(!one.grants.is_empty());
                        }
                    }
                }
            }
        }
        println!("opened {opened}, refused {refused:?}");
        assert!(opened > 100, "{opened}");
        // Each reason that an organization can be told of came up.
        for reason in ["app_off", "not_a_member", "membership_ended", "no_access"] {
            assert!(refused.get(reason).copied() > Some(20), "{refused:?}");
        }
    }

    /// Everybody is in twelve groups, and one of these was given the app: the other eleven are not read,
    /// whatever Postgres has counted, and nobody is read twice for the parts that come after.
    #[tokio::test]
    async fn who_cannot_open_an_app_is_told_without_the_other_groups_of_each() {
        const PEOPLE: usize = 3000;
        const TIMES: usize = 8;
        for (rows, pages, of_indexes) in [(0, 0, 2), (0, 500, 200), (3, 1, 1)] {
            let mut fixture = Fixture::create().await;
            let fill = format!(
                "INSERT INTO people (id, name)
                    SELECT gen_random_uuid(), 'Many ' || n FROM generate_series(1, {PEOPLE}) n;
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                    SELECT gen_random_uuid(), '{0}', id, name,
                        replace(lower(name), ' ', '-') || '@example.com'
                    FROM people WHERE name LIKE 'Many %';
                INSERT INTO groups (id, organization_id, name, title)
                    SELECT gen_random_uuid(), '{0}', 'many-' || n, 'Many ' || n
                    FROM generate_series(1, 12) n;
                INSERT INTO group_members (organization_id, group_id, membership_id)
                    SELECT '{0}', g.id, m.id FROM groups g, memberships m
                    WHERE g.organization_id = '{0}' AND g.name LIKE 'many-%'
                        AND m.organization_id = '{0}' AND m.name LIKE 'Many %';
                INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    SELECT gen_random_uuid(), '{0}', (SELECT id FROM issuers LIMIT 1), 'many', 'Many';
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                    SELECT '{0}', id, '{0}' FROM apps WHERE name = 'many';
                INSERT INTO access (id, organization_id, app_id, group_id)
                    SELECT gen_random_uuid(), '{0}', p.id, g.id FROM apps p, groups g
                    WHERE p.name = 'many' AND g.name = 'many-1' AND g.organization_id = '{0}'",
                fixture.a.organization
            );
            fixture.database.run(fill).await;
            fixture.count_as(rows, pages, of_indexes).await;
            let by = Acting::operator(fixture.a.organization);
            let cannot = OpeningFilter {
                opens: Some(false),
                search: Some(hallkeep_core::Words(vec!["many".to_owned()])),
                ..OpeningFilter::default()
            };
            let app = Ref::Name("many".to_owned());
            let tables = ["memberships", "group_members", "access", "groups"];
            let mut before = Vec::new();
            for table in tables {
                before.push(fixture.all_read_of(table).await);
            }
            for _ in 0..TIMES {
                let who = fixture
                    .store
                    .who_can_open(&by, &app, &cannot, page(), now())
                    .await;
                assert_eq!(who.unwrap().items.len(), 0);
            }
            for (table, before) in tables.into_iter().zip(before) {
                let read = fixture.all_read_of(table).await - before;
                println!("{table}, {rows} rows on {pages} pages: {}", read / TIMES);
                let most = match table {
                    "memberships" | "group_members" => PEOPLE + PEOPLE / 2,
                    _ => 200,
                };
                assert!(
                    read < most * TIMES,
                    "{table}, {rows} rows on {pages} pages: {read}"
                );
            }
        }
    }

    /// An organization with 5000 people, 200 groups and 300 apps, some of them given to thousands one by
    /// one. Postgres gives up on a list that takes a second (`Limits` in `scope`), so nothing here looks
    /// at the clock, which on a busy machine tells of the machine.
    #[tokio::test]
    async fn who_can_open_what_is_quick_with_thousands_of_people() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let sql = format!(
            "INSERT INTO people (id, name) SELECT gen_random_uuid(), 'Many ' || n
                FROM generate_series(1, 5000) n;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), '{0}', id, name, replace(lower(name), ' ', '-') || '@example.com'
                FROM people WHERE name LIKE 'Many %';
            INSERT INTO groups (id, organization_id, name, title)
                SELECT gen_random_uuid(), '{0}', 'many-' || n, 'Many ' || n FROM generate_series(1, 200) n;
            INSERT INTO group_members (organization_id, group_id, membership_id)
                SELECT '{0}', g.id, m.id
                FROM (SELECT id, row_number() OVER () AS n FROM memberships
                    WHERE organization_id = '{0}' AND name LIKE 'Many %') m
                JOIN (SELECT id, row_number() OVER () AS n FROM groups
                    WHERE organization_id = '{0}' AND name LIKE 'many-%') g ON (m.n * 7 + g.n) % 20 = 0;
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT gen_random_uuid(), '{0}', (SELECT id FROM issuers LIMIT 1), 'many-' || n, 'Many ' || n
                FROM generate_series(1, 300) n;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT '{0}', id, '{0}' FROM apps WHERE name LIKE 'many-%';
            INSERT INTO access (id, organization_id, app_id, group_id)
                SELECT gen_random_uuid(), '{0}', p.id, g.id FROM apps p, groups g
                WHERE p.name LIKE 'many-%' AND g.name = p.name;
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), '{0}', p.id, m.id FROM apps p, memberships m
                WHERE p.name IN ('many-1', 'many-2') AND m.organization_id = '{0}' AND m.name LIKE 'Many %';
            ANALYZE memberships, groups, group_members, apps, app_organizations, access",
            a.organization
        );
        fixture.database.run(sql).await;
        let by = Acting::operator(a.organization);
        let filter = |opens: Option<bool>, search: Option<&str>| OpeningFilter {
            person: None,
            opens,
            search: search.map(|word| hallkeep_core::Words(vec![word.to_owned()])),
            ended: false,
        };
        let named = |name: &str| Ref::Name(name.to_owned());
        for (what, app, filter, expected) in [
            ("a page of everyone", "many-1", filter(None, None), 200),
            (
                "those who can, all of them",
                "many-1",
                filter(Some(true), None),
                200,
            ),
            (
                "those who cannot, who are 3 at the end",
                "many-1",
                filter(Some(false), None),
                3,
            ),
            (
                "those who can, who are 1 in 20",
                "many-9",
                filter(Some(true), None),
                200,
            ),
            (
                "those who can, of whom there are none",
                "many-250",
                filter(Some(true), None),
                0,
            ),
            (
                "one of them by name",
                "many-1",
                filter(None, Some("many-4321")),
                1,
            ),
        ] {
            let begun = Instant::now();
            let app = named(app);
            let who = store.who_can_open(&by, &app, &filter, page(), now()).await;
            let who = who.unwrap().items;
            let took = begun.elapsed();
            println!("{what}: {took:?}");
            assert_eq!(who.len(), expected, "{what}");
        }
        let (app, only) = (named("many-1"), filter(None, Some("many-4321")));
        let one = store.who_can_open(&by, &app, &only, page(), now()).await;
        let person = one.unwrap().items[0].what.id;
        for (what, filter, at_least) in [
            ("a page of the apps of one", filter(None, None), 200),
            ("those that they can open", filter(Some(true), None), 10),
        ] {
            let begun = Instant::now();
            let apps = store.what_opens(&by, person, &filter, page(), now());
            let apps = apps.await.unwrap().items;
            let took = begun.elapsed();
            println!("{what}: {} in {took:?}", apps.len());
            assert!(apps.len() >= at_least, "{what}: {}", apps.len());
        }
    }

    /// Each organization's log is as long as it says, and what is older goes by itself.
    #[tokio::test]
    async fn old_entries_go_by_themselves_and_no_others() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        set_roles(&fixture, a, &a.admin, &[Role::Owner]).await;
        let by = inside(store, a, &a.admin).await;
        let change = |days| SettingsChange {
            audit_kept_days: Some(days),
            ..SettingsChange::default()
        };
        let is = store.settings(&by).await.unwrap();
        assert_eq!(is.audit_kept_days, 365, "a year, unless it is changed");
        for days in [29, 3661] {
            let refused = store.change_settings(&by, None, &change(days)).await;
            assert!(matches!(refused, Err(Error::Invalid { .. })), "{days}");
        }
        let shorter = store.change_settings(&by, None, &change(30)).await;
        assert_eq!(shorter.unwrap().audit_kept_days, 30);
        // More than go at once.
        let old = format!(
            "INSERT INTO audit_log (id, organization_id, at, kind, actor)
            SELECT gen_random_uuid(), o, now() - make_interval(days => d), 'old', 'system'
            FROM unnest(ARRAY['{}', '{}', NULL]::uuid[]) o, unnest(ARRAY[29, 31, 364, 366, 401]) d,
                generate_series(1, 2000)",
            a.organization, b.organization
        );
        fixture.database.run(old).await;
        assert_eq!(store.remove_old_entries().await, Ok(8000 + 4000 + 2000));
        assert_eq!(store.remove_old_entries().await, Ok(0));
        let left =
            "SELECT string_agg(coalesce(o.name, 'none') || ' ' || c.left, ', ' ORDER BY o.name)
            FROM (SELECT organization_id, count(*) AS left FROM audit_log WHERE kind = 'old'
                GROUP BY 1) c LEFT JOIN organizations o ON o.id = c.organization_id";
        let left = fixture.database.value(left).await;
        assert_eq!(left, "org-a 2000, org-b 6000, none 8000");
    }

    /// Refusal R21: someone whose membership has ended is given nothing, and is not found where only
    /// those who are here now belong.
    #[tokio::test]
    async fn someone_who_has_left_is_given_nothing_and_opens_nothing() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let ended = a.ended.membership;
        let not_there = Err(missing(Thing::Person));
        let given = store.give_role(&by, ended, Role::Admin).await;
        assert_eq!(given.map(drop), not_there);
        let to = Holder::Person(ended);
        let app = Ref::Id(a.app);
        let given = store.grant(&by, &app, &to, None, None, now()).await;
        assert_eq!(given.map(drop), not_there);
        let everything = OpeningFilter::default();
        let what = store.what_opens(&by, ended, &everything, page(), now());
        let what = what.await.unwrap().items;
        assert!(what.iter().all(|one| one.opens == Err(Reason::Ended)));
        let (person, session) = (a.ended.person, a.ended.session);
        let inside = decide_inside(store, person, a.organization, session, now()).await;
        assert!(inside.unwrap().is_err());
    }
}
