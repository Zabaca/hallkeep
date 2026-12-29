//! What an app's own key does at a customer of it (ticket 42, refusal R58). `core` has let the key in by the time
//! any of this is called. A change holds the customer and reads again what may have ended meanwhile.

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::{
    AccessId, ActingForApp, Actor, AppId, AppInvitation, AppPeople, AppPerson, CustomerSeen, Event,
    Failure, ForCustomer, Holder, InvitesToApp, Listed, MembershipId, Mention, Named, NotAllowed,
    Page, PersonId, Ref, RoleId, Thing, Through,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::invitations::{To, WithApp};
use crate::manage::{mention, missing, rows_of};
use crate::scope::{InOrganization, Tx};
use crate::tokens::Gives;
use crate::turns::Caller;

impl Store {
    /// A change at a customer by the app's own key. It holds the customer, as every change there does, and not the
    /// app's organization, whose admins would wait behind the invitations of every customer. `takes` says that it
    /// takes something away, which goes before what only changes something.
    pub(crate) async fn change_for_app<T, W, F>(
        &self,
        by: &ActingForApp,
        takes: bool,
        needs: &[ForCustomer],
        work: W,
    ) -> Result<T>
    where
        W: Fn(Tx<InOrganization>, Mention<AppId>) -> F,
        F: Future<Output = Result<(Tx<InOrganization>, T)>>,
    {
        let end = takes.then(|| Caller::Acting {
            through: Through::Key(by.key()),
            role: by.role(),
        });
        self.change_in(by.customer(), end, |mut tx| {
            let work = &work;
            async move {
                tx.hold().await?;
                let (tx, app) = tx.app_still_acts(by, needs).await?;
                work(tx, app).await
            }
        })
        .await
    }
}

impl Tx<InOrganization> {
    /// Whether the key still does this, and the app is still on and open to the customer. Each is read with a lock
    /// that whoever ends it waits for, in the app's organization. Returns to the customer.
    async fn app_still_acts(
        self,
        by: &ActingForApp,
        needs: &[ForCustomer],
    ) -> Result<(Self, Mention<AppId>)> {
        let mut tx = self.in_organization(by.owner()).await?;
        let (role, person) = tx.role_of_key(by.key()).await?;
        if let Some(person) = person {
            tx.is_by(person, None);
        }
        if !role.is_some_and(|role| needs.iter().all(|what| role.may(what.needs()))) {
            return Err(NotAllowed::Permission.into());
        }
        // The app before the opening, which is the order in which removing an app takes them.
        let app = sqlx::query(
            "SELECT id, name::text, title::text, disabled_at IS NOT NULL AS off FROM apps
            WHERE organization_id = $1 AND id = $2 FOR SHARE",
        )
        .bind(tx.organization())
        .bind(by.app().as_uuid())
        .fetch_optional(tx.connection())
        .await?;
        let app = app.ok_or(missing(Thing::Customer))?;
        let made: Option<bool> = sqlx::query_scalar(
            "SELECT made_for_app FROM app_organizations
            WHERE organization_id = $1 AND app_id = $2 AND served_organization_id = $3 FOR SHARE",
        )
        .bind(tx.organization())
        .bind(by.app().as_uuid())
        .bind(by.customer().as_uuid())
        .fetch_optional(tx.connection())
        .await?;
        if made != Some(true) {
            return Err(missing(Thing::Customer));
        }
        if app.try_get("off")? {
            return Err(Failure::CustomerAppOff.into());
        }
        let app = mention(&app, ["id", "name", "title"], AppId::from_uuid)?;
        Ok((tx.in_organization(by.customer()).await?, app))
    }

    pub(crate) async fn seen_by_app(&mut self, app: AppId) -> Result<CustomerSeen> {
        let row = sqlx::query(
            "SELECT served_title::text AS title, their_id FROM app_organizations
            WHERE served_organization_id = $1 AND app_id = $2 AND made_for_app",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(missing(Thing::Customer))?;
        Ok(CustomerSeen {
            id: hallkeep_core::OrganizationId::from_uuid(self.organization()),
            title: row.try_get("title")?,
            their_id: row.try_get("their_id")?,
        })
    }

    /// Those who have the app here, or the one with this id, in the order of their ids.
    async fn with_the_app(
        self,
        by: &ActingForApp,
        only: Option<MembershipId>,
        page: &Page<MembershipId>,
    ) -> Result<(Self, Listed<AppPerson>)> {
        let mut tx = self;
        let rows = sqlx::query(
            "SELECT m.id, m.person_id, m.name::text AS name, m.address_said, m.address_key,
                EXISTS (SELECT FROM access a WHERE a.organization_id = $1 AND a.app_id = $2
                    AND a.membership_id = m.id) AS by_name,
                EXISTS (SELECT FROM group_members g JOIN access a ON a.organization_id = $1
                        AND a.group_id = g.group_id AND a.app_id = $2
                    WHERE g.organization_id = $1 AND g.membership_id = m.id) AS by_group,
                ARRAY(SELECT r.key::text FROM access a
                    JOIN roles r ON r.app_id = a.app_id AND r.id = a.role_id
                    WHERE a.organization_id = $1 AND a.app_id = $2 AND (a.membership_id = m.id
                        OR a.group_id IN (SELECT g.group_id FROM group_members g
                            WHERE g.organization_id = $1 AND g.membership_id = m.id))) AS roles
            FROM memberships m
            WHERE m.organization_id = $1 AND m.ended_at IS NULL
                AND ($3::uuid IS NULL OR m.id > $3) AND ($4::uuid IS NULL OR m.id = $4)
                AND m.id = ANY (ARRAY(
                    SELECT a.membership_id FROM access a
                    WHERE a.organization_id = $1 AND a.app_id = $2 AND a.membership_id IS NOT NULL
                    UNION
                    SELECT g.membership_id FROM access a JOIN group_members g
                        ON g.organization_id = $1 AND g.group_id = a.group_id
                    WHERE a.organization_id = $1 AND a.app_id = $2))
            ORDER BY m.id LIMIT $5",
        )
        .bind(tx.organization())
        .bind(by.app().as_uuid())
        .bind(page.after.map(MembershipId::as_uuid))
        .bind(only.map(MembershipId::as_uuid))
        .bind(rows_of(page))
        .fetch_all(tx.connection())
        .await?;

        let mut people = BTreeSet::new();
        for row in &rows {
            people.insert(PersonId::from_uuid(row.try_get("person_id")?));
        }
        let shown = tx.shown_addresses(&people).await?;
        // What an app knows somebody by is written down with its organization.
        let customer = hallkeep_core::OrganizationId::from_uuid(tx.organization());
        let ids: Vec<Uuid> = people.iter().map(|person| person.as_uuid()).collect();
        let mut owner = tx.in_organization(by.owner()).await?;
        let subjects: Vec<(Uuid, Option<String>)> = sqlx::query_as(
            "SELECT p.id, app_calls($1, $2, p.id) FROM unnest($3::uuid[]) AS p (id)",
        )
        .bind(owner.organization())
        .bind(by.app().as_uuid())
        .bind(&ids)
        .fetch_all(owner.connection())
        .await?;
        let tx = owner.in_organization(customer).await?;
        let subjects: HashMap<Uuid, Option<String>> = subjects.into_iter().collect();

        let limit = usize::from(page.limit);
        let more = rows.len() > limit;
        let read = |row: &PgRow| -> Result<AppPerson> {
            let person = PersonId::from_uuid(row.try_get("person_id")?);
            // The rule by which a sign-in tells an address (R43). The one that the organization wrote down is
            // never told as it stands.
            let said: bool = row.try_get("address_said")?;
            let key: String = row.try_get("address_key")?;
            let address = shown.get(&person).into_iter().flatten();
            let address = address
                .filter(|address| said && address.to_ascii_lowercase() == key)
                .min()
                .cloned();
            let roles: Vec<String> = row.try_get("roles")?;
            Ok(AppPerson {
                membership: MembershipId::from_uuid(row.try_get("id")?),
                name: row.try_get("name")?,
                subject: subjects.get(&person.as_uuid()).cloned().flatten(),
                address,
                roles: roles.into_iter().collect(),
                by_name: row.try_get("by_name")?,
                by_group: row.try_get("by_group")?,
            })
        };
        let items = rows.iter().take(limit).map(read).collect::<Result<_>>()?;
        Ok((tx, Listed { items, more }))
    }

    async fn one_with_the_app(
        self,
        by: &ActingForApp,
        id: MembershipId,
    ) -> Result<(Self, AppPerson)> {
        let page = Page {
            after: None,
            limit: 1,
        };
        let (tx, found) = self.with_the_app(by, Some(id), &page).await?;
        let found = found.items.into_iter().next();
        Ok((tx, found.ok_or(missing(Thing::Person))?))
    }

    /// The invitations that wait and bring the app are told on the first page. There are never more than may
    /// be open.
    pub(crate) async fn people_of_app(
        self,
        by: &ActingForApp,
        page: &Page<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<(Self, AppPeople)> {
        let (mut tx, people) = self.with_the_app(by, None, page).await?;
        let invitations = match page.after {
            None => tx.waiting_for_app(by.app(), None, now).await?,
            Some(_) => Vec::new(),
        };
        Ok((
            tx,
            AppPeople {
                people,
                invitations,
            },
        ))
    }

    async fn waiting_for_app(
        &mut self,
        app: AppId,
        address: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<Vec<AppInvitation>> {
        let rows = sqlx::query(
            "SELECT i.address::text AS address, r.key::text AS role FROM invitations i
            LEFT JOIN roles r ON r.app_id = i.gives_app AND r.id = i.gives_role
            WHERE i.organization_id = $1 AND i.gives_app = $2 AND i.used_at IS NULL
                AND i.revoked_at IS NULL AND i.expires_at > $3
                AND ($4::text IS NULL OR i.address_key = lower($4 COLLATE \"C\"))
            ORDER BY i.id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(now)
        .bind(address)
        .fetch_all(self.connection())
        .await?;
        rows.iter()
            .map(|row| {
                Ok(AppInvitation {
                    address: row.try_get("address")?,
                    role: row.try_get("role")?,
                })
            })
            .collect()
    }

    /// Whether the organization took the app from them since it last gave it (migration 0065).
    async fn was_taken(&mut self, app: AppId, member: MembershipId) -> Result<()> {
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM app_access_taken
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if taken {
            return Err(Failure::TheirAdminDecides.into());
        }
        Ok(())
    }

    async fn role_here(
        &mut self,
        app: AppId,
        role: Option<&Ref<RoleId>>,
    ) -> Result<Option<(RoleId, String)>> {
        let Some(role) = role else {
            return Ok(None);
        };
        let found = self.app_role(app, role).await?;
        Ok(Some((found.id, found.name)))
    }

    /// See [`hallkeep_core::Customers::invite_to_app`].
    pub(crate) async fn invite_to_app(
        self,
        by: &ActingForApp,
        app: Mention<AppId>,
        new: &InvitesToApp,
        letters_a_day: i64,
        now: OffsetDateTime,
    ) -> Result<(Self, AppInvitation)> {
        let mut tx = self;
        let role = tx.role_here(app.id, new.role.as_ref()).await?;
        let role_id = role.as_ref().map(|(id, _)| *id);
        // As an invitation finds whoever belongs here already.
        let member: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM memberships WHERE organization_id = $1 AND ended_at IS NULL
                AND address_key = lower($2 COLLATE \"C\") ORDER BY id LIMIT 1",
        )
        .bind(tx.organization())
        .bind(&new.address)
        .fetch_optional(tx.connection())
        .await?;
        let answer = AppInvitation {
            address: new.address.clone(),
            role: role.map(|(_, name)| name),
        };
        if let Some(member) = member {
            let member = MembershipId::from_uuid(member);
            tx.was_taken(app.id, member).await?;
            let member = tx.person_now(member).await?;
            let by_app = Some(app.clone());
            tx.give_with_invitation(app.id, role_id.map(RoleId::as_uuid), member, by_app)
                .await?;
            return Ok((tx, answer));
        }
        if tx.who_left(&new.address).await?.is_some() {
            return Err(Failure::TheirAdminDecides.into());
        }
        // One that waits and brings the app is all that a second request asks for, and no letter goes out again.
        let waits = tx.waiting_for_app(app.id, Some(&new.address), now).await?;
        if let Some(waits) = waits.into_iter().next() {
            return Ok((tx, waits));
        }

        let customer = hallkeep_core::OrganizationId::from_uuid(tx.organization());
        let mut owner = tx.in_organization(by.owner()).await?;
        owner.may_write_for_app(letters_a_day, now).await?;
        let title: Mention<hallkeep_core::OrganizationId> = owner.customer_named(by).await?;
        owner.word.key = Some(by.key());
        let invited = Event::CustomerInvited {
            app: app.clone(),
            customer: title,
        };
        owner.record(Actor::Agent(by.agent()), &invited).await?;
        owner.word.key = None;
        let mut tx = owner.in_organization(customer).await?;

        let to = To {
            address: &new.address,
            name: None,
            role: hallkeep_core::Role::Member,
            groups: &[],
            with_app: Some(WithApp {
                app: app.id,
                role: role_id,
            }),
            by_app: Some(app),
        };
        // Nobody here invites, and the limits of the organization hold all the same.
        let maker = (Actor::System, Through::Machine);
        tx.make_invitation(
            hallkeep_core::InvitationId::new(),
            maker,
            &to,
            &new.link,
            letters_a_day,
            now,
        )
        .await?;
        Ok((tx, answer))
    }

    async fn customer_named(
        &mut self,
        by: &ActingForApp,
    ) -> Result<Mention<hallkeep_core::OrganizationId>> {
        let row = sqlx::query(
            "SELECT served_organization_id AS id, served_name::text AS name, served_title::text AS title
            FROM app_organizations
            WHERE organization_id = $1 AND app_id = $2 AND served_organization_id = $3",
        )
        .bind(self.organization())
        .bind(by.app().as_uuid())
        .bind(by.customer().as_uuid())
        .fetch_one(self.connection())
        .await?;
        mention(
            &row,
            ["id", "name", "title"],
            hallkeep_core::OrganizationId::from_uuid,
        )
    }

    /// The letters that the app's keys cause count with the customers that were made today, in the app's
    /// organization. One at a time, or many at once would each find room.
    async fn may_write_for_app(&mut self, letters_a_day: i64, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('customer letters of ' || $1::uuid::text, 0))",
        )
        .bind(self.organization())
        .execute(self.connection())
        .await?;
        self.may_write_to_more_customers(letters_a_day, now).await
    }

    /// See [`hallkeep_core::Customers::give_app`].
    pub(crate) async fn give_app(
        self,
        by: &ActingForApp,
        app: Mention<AppId>,
        to: MembershipId,
        role: Option<&Ref<RoleId>>,
    ) -> Result<(Self, AppPerson)> {
        let mut tx = self;
        let member = tx.person_now(to).await?;
        tx.was_taken(app.id, to).await?;
        let role = tx.role_here(app.id, role).await?.map(|(id, _)| id);
        let by_app = Some(app.clone());
        // What they are to have is given before what they had is taken, so that no sign-in ends between.
        tx.give_with_invitation(app.id, role.map(RoleId::as_uuid), member.clone(), by_app)
            .await?;
        tx.take_by_name(&app, &member, Some(role)).await?;
        tx.one_with_the_app(by, to).await
    }

    /// Takes what somebody has of the app by their own name, but for the role that they keep. What the app's key
    /// takes is not remembered, and it may give it back.
    async fn take_by_name(
        &mut self,
        app: &Mention<AppId>,
        member: &Named<MembershipId>,
        keep: Option<Option<RoleId>>,
    ) -> Result<usize> {
        let ways: Vec<(Uuid, Option<String>)> = sqlx::query_as(
            "SELECT a.id, r.key::text FROM access a
            LEFT JOIN roles r ON r.app_id = a.app_id AND r.id = a.role_id
            WHERE a.organization_id = $1 AND a.app_id = $2 AND a.membership_id = $3
                AND ($4 OR a.role_id IS DISTINCT FROM $5)
            ORDER BY a.id",
        )
        .bind(self.organization())
        .bind(app.id.as_uuid())
        .bind(member.id.as_uuid())
        .bind(keep.is_none())
        .bind(keep.flatten().map(RoleId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        let taken = ways.len();
        for (id, role) in ways {
            let _ended = self
                .end_without_remembering(Gives::Grant(AccessId::from_uuid(id)))
                .await?;
            sqlx::query("DELETE FROM access WHERE organization_id = $1 AND id = $2")
                .bind(self.organization())
                .bind(id)
                .execute(self.connection())
                .await?;
            let event = Event::AccessTaken {
                app: app.clone(),
                from: Holder::Person(member.clone()),
                role,
                by_app: Some(app.clone()),
            };
            self.record(Actor::System, &event).await?;
        }
        Ok(taken)
    }

    /// See [`hallkeep_core::Customers::take_app`].
    pub(crate) async fn take_app(
        self,
        app: Mention<AppId>,
        from: MembershipId,
    ) -> Result<(Self, ())> {
        let mut tx = self;
        let member = tx.person_now(from).await?;
        let by_group: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM group_members g JOIN access a ON a.organization_id = $1
                    AND a.group_id = g.group_id AND a.app_id = $2
                WHERE g.organization_id = $1 AND g.membership_id = $3)",
        )
        .bind(tx.organization())
        .bind(app.id.as_uuid())
        .bind(from.as_uuid())
        .fetch_one(tx.connection())
        .await?;
        if by_group {
            return Err(Failure::AccessThroughGroup.into());
        }
        if tx.take_by_name(&app, &member, None).await? == 0 {
            return Err(missing(Thing::Access));
        }
        Ok((tx, ()))
    }
}
