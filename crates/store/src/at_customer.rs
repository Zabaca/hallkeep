//! What an app's own key does at a customer of it (ticket 42, refusal R58). `core` has let the key in by the time
//! any of this is called. A change holds the customer and reads again what may have ended meanwhile.

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::{
    AccessId, ActingForApp, Actor, AppId, AppInvitation, AppPeople, AppPerson, CustomerSeen, Event,
    Failure, ForCustomer, Holder, InvitationFailure, InvitesToApp, Listed, MembershipId, Mention,
    Named, NotAllowed, Page, PersonId, Ref, RoleId, Thing, Through,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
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
    /// be open. Whom an admin there invited, or an agent there, is not the key's to know of.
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
                AND i.made_by_membership IS NULL AND i.made_by_agent IS NULL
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

    /// Whether an invitation to this address was ended here, is still kept, and nobody here has invited the address
    /// again since. The key ends none, so somebody here did. One that ran out by itself does not count.
    async fn had_one_ended(&mut self, address: &str) -> Result<bool> {
        let ended = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM invitations e WHERE e.organization_id = $1
                AND e.address_key = lower($2 COLLATE \"C\") AND e.revoked_at IS NOT NULL
                AND NOT EXISTS (SELECT FROM invitations n WHERE n.organization_id = $1
                    AND n.address_key = e.address_key AND n.created_at > e.created_at
                    AND (n.made_by_membership IS NOT NULL OR n.made_by_agent IS NOT NULL)))",
        )
        .bind(self.organization())
        .bind(address)
        .fetch_one(self.connection())
        .await?;
        Ok(ended)
    }

    /// Whether the key may not let them in: the organization took the app from them, or said no to their asking for
    /// it, since it last gave it (migration 0065); their asking for it is open; or they signed up there and nobody
    /// has let them into the app.
    async fn was_taken(&mut self, app: AppId, member: MembershipId) -> Result<()> {
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM app_access_taken
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3)
            OR EXISTS (SELECT FROM access_requests WHERE organization_id = $1 AND app_id = $2
                AND membership_id = $3 AND expires_at > now())
            OR EXISTS (SELECT FROM memberships m WHERE m.organization_id = $1 AND m.id = $3 AND m.is_stranger
                AND NOT EXISTS (SELECT FROM access a WHERE a.organization_id = $1 AND a.app_id = $2
                    AND (a.membership_id = $3 OR a.group_id IN (SELECT g.group_id FROM group_members g
                        WHERE g.organization_id = $1 AND g.membership_id = $3))))",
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

    /// Whether this membership of the organization has ended.
    async fn has_left(&mut self, member: MembershipId) -> Result<bool> {
        let left = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM memberships
                WHERE organization_id = $1 AND id = $2 AND ended_at IS NOT NULL)",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        Ok(left)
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

        if tx.had_one_ended(&new.address).await? {
            return Err(Failure::TheirAdminDecides.into());
        }

        let customer = hallkeep_core::OrganizationId::from_uuid(tx.organization());
        let mut owner = tx.in_organization(by.owner()).await?;
        // Where new people wait for a yes there, the key invites nobody new past it.
        let new_ones_wait: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM sign_ups WHERE organization_id = $1 AND app_id = $2
                AND into_organization_id = $3 AND on_since IS NOT NULL AND waits)",
        )
        .bind(owner.organization())
        .bind(app.id.as_uuid())
        .bind(customer.as_uuid())
        .fetch_one(owner.connection())
        .await?;
        if new_ones_wait {
            return Err(Failure::TheirAdminDecides.into());
        }
        owner.may_write_for_app(letters_a_day, now).await?;
        owner
            .writes_to_for_a_customer(&new.address_mark, now)
            .await?;
        let title: Mention<hallkeep_core::OrganizationId> = owner.customer_named(by).await?;
        owner.word.key = Some(by.key());
        let invited = Event::CustomerInvited {
            app: app.clone(),
            customer: title,
        };
        owner.record(Actor::Agent(by.agent()), &invited).await?;
        owner.word.key = None;
        let tx = owner.in_organization(customer).await?;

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
        let made = tx
            .make_invitation(
                hallkeep_core::InvitationId::new(),
                maker,
                &to,
                &new.link,
                letters_a_day,
                now,
            )
            .await;
        // The customer's own invitation, to whatever else, is not the key's to know of.
        let tx = match made {
            Err(Error::Management(Failure::Invitation(InvitationFailure::InvitedAlready(_)))) => {
                return Err(Failure::TheirAdminDecides.into());
            }
            made => made?,
        };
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
        // Whoever left is answered as whoever lost the app.
        let member = match tx.person_now(to).await {
            Err(error) if error == missing(Thing::Person) && tx.has_left(to).await? => {
                return Err(Failure::TheirAdminDecides.into());
            }
            found => found?,
        };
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
        // Whoever left and whoever has no access are answered alike.
        let member = match tx.person_now(from).await {
            Err(error) if error == missing(Thing::Person) => return Err(missing(Thing::Access)),
            found => found?,
        };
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

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Accepted, Acting, Customers, Departures, Failure, InvitationId, Invitations, InvitesToApp,
        Management, NewInvitation, NewLink, Role, decide_for_customer,
    };
    use hallkeep_core::{AccessId, GroupId, Holder, MembershipId, OrganizationId, Ref, Thing};
    use hallkeep_core::{AccessRequestId, Answer, Answers};
    use hallkeep_core::{JobId, Letter, MailRoute, NewJob, Whose, Work};
    use hallkeep_core::{Keeps, SignedUp, SignsUpTo, WhoSignsUp};
    use hallkeep_core::{NameParts, NewMeans, NewPasskey, NewPerson, NotAllowed, PersonId};
    use sqlx::{AssertSqlSafe, Executor};
    use uuid::Uuid;

    use super::*;
    use crate::customers::ByAddress;
    use crate::customers::tests::{customer, full, key, opens_to, shown, signs, with};
    use crate::invitations::tests::joins;
    use crate::testing::{Fixture, open, patient, until};

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    /// A customer of `a`'s app where Robin belongs, the app's key, and an admin's hand there.
    struct There {
        fixture: Fixture,
        key: ActingForApp,
        id: OrganizationId,
        admin: Acting,
        robin: MembershipId,
        /// Holds nothing until a test puts it there.
        group: GroupId,
    }

    const ADDRESS: &str = "robin@example.com";

    async fn there() -> There {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let new = customer(a.app, 1);
        let made = store.make_customer(&operator, &new, None, now()).await;
        made.unwrap();
        key(store, &operator, Role::Admin, Some(&[a.app]), 9).await;
        let at = decide_for_customer(store, [9; 32], a.app, new.id, now()).await;
        let key = at.unwrap().unwrap();
        let (robin, group) = (MembershipId::new(), GroupId::new());
        let sql = format!(
            "INSERT INTO memberships (id, organization_id, person_id, name, address)
            VALUES ('{}', '{id}', '{}', 'Robin', '{ADDRESS}');
            INSERT INTO groups (id, organization_id, name, title) VALUES ('{}', '{id}', 'bakers', 'Bakers')",
            robin.as_uuid(),
            a.member.person.as_uuid(),
            group.as_uuid(),
            id = new.id,
        );
        fixture.database.run(sql).await;
        There {
            key,
            id: new.id,
            admin: Acting::operator(new.id),
            robin,
            group,
            fixture,
        }
    }

    impl There {
        /// Robin asks for the app there, and an admin has not answered.
        async fn asks(&self) -> AccessRequestId {
            let a = &self.fixture.a;
            let id = AccessRequestId::new();
            let sql = format!(
                "INSERT INTO access_requests
                    (organization_id, id, app_id, membership_id, person_id, created_at, expires_at)
                VALUES ('{}', '{}', '{}', '{}', '{}', now(), now() + interval '9 days')",
                self.id,
                id.as_uuid(),
                a.app,
                self.robin.as_uuid(),
                a.member.person.as_uuid()
            );
            self.fixture.database.run(sql).await;
            id
        }

        async fn admin_gives(&self, to: Holder<MembershipId, Ref<GroupId>>) -> AccessId {
            let app = Ref::Id(self.fixture.a.app);
            let given = self
                .fixture
                .store
                .grant(&self.admin, &app, &to, None, None, now());
            given.await.unwrap().into_inner().id
        }

        async fn by_name(&self) -> AccessId {
            self.admin_gives(Holder::Person(self.robin)).await
        }

        async fn to_the_group(&self) -> AccessId {
            self.admin_gives(Holder::Group(Ref::Id(self.group))).await
        }

        async fn joins_the_group(&self) {
            let group = Ref::Id(self.group);
            let added = self
                .fixture
                .store
                .add_to_group(&self.admin, &group, self.robin);
            added.await.unwrap();
        }

        async fn leaves_the_group(&self) {
            let group = Ref::Id(self.group);
            let removed = self
                .fixture
                .store
                .remove_from_group(&self.admin, &group, self.robin);
            removed.await.unwrap();
        }

        async fn admin_takes(&self, id: AccessId) {
            let removed = self.fixture.store.remove_grant(&self.admin, id);
            removed.await.unwrap();
        }

        /// Whether it is written down that the app was taken from them.
        async fn is_kept(&self) -> bool {
            let sql = format!(
                "SELECT count(*) FROM app_access_taken WHERE organization_id = '{}' AND membership_id = '{}'",
                self.id,
                self.robin.as_uuid()
            );
            self.fixture.database.value(sql).await == "1"
        }

        fn invitation(&self) -> InvitesToApp {
            InvitesToApp {
                address: ADDRESS.to_owned(),
                address_mark: [1; 32],
                role: None,
                link: NewLink {
                    hash: *Uuid::now_v7().as_bytes().repeat(2).first_chunk().unwrap(),
                    letter: None,
                    handed: false,
                },
            }
        }

        /// Both ways by which the key would give the app.
        async fn key_is_refused(&self) {
            let store = &self.fixture.store;
            let refused = Err(Error::Management(Failure::TheirAdminDecides));
            let given = store.give_app(&self.key, self.robin, None).await;
            assert_eq!(given.map(drop), refused);
            let invited = store
                .invite_to_app(&self.key, &self.invitation(), now())
                .await;
            assert_eq!(invited.map(drop), refused);
        }

        async fn key_may_give(&self) {
            let store = &self.fixture.store;
            let invited = store
                .invite_to_app(&self.key, &self.invitation(), now())
                .await;
            invited.unwrap();
            let given = store.give_app(&self.key, self.robin, None).await;
            given.unwrap();
        }
    }

    /// R58, one way after the other by which the organization takes the app.
    #[tokio::test]
    async fn what_the_organization_took_away_by_name_the_key_does_not_give_back() {
        let there = there().await;
        let given = there.by_name().await;
        assert!(!there.is_kept().await);
        there.admin_takes(given).await;
        assert!(there.is_kept().await);
        there.key_is_refused().await;
        // The admin gives it again, and may the key.
        there.by_name().await;
        assert!(!there.is_kept().await);
        there.key_may_give().await;
    }

    #[tokio::test]
    async fn what_went_with_a_group_the_key_does_not_give_back() {
        for way in ["out of the group", "off the group", "the group"] {
            let there = there().await;
            there.joins_the_group().await;
            let given = there.to_the_group().await;
            match way {
                "out of the group" => there.leaves_the_group().await,
                "off the group" => there.admin_takes(given).await,
                _ => {
                    let group = Ref::Id(there.group);
                    let removed = there.fixture.store.remove_group(&there.admin, &group);
                    removed.await.unwrap();
                }
            }
            assert!(there.is_kept().await, "{way}");
            there.key_is_refused().await;
        }
    }

    #[tokio::test]
    async fn whoever_has_it_another_way_has_lost_nothing_and_a_group_gives_it_back() {
        let there = there().await;
        there.joins_the_group().await;
        let by_group = there.to_the_group().await;
        let by_name = there.by_name().await;
        there.admin_takes(by_name).await;
        assert!(!there.is_kept().await);
        let by_name = there.by_name().await;
        there.leaves_the_group().await;
        assert!(!there.is_kept().await);
        there.admin_takes(by_name).await;
        assert!(there.is_kept().await);

        // Into a group that has it.
        there.joins_the_group().await;
        assert!(!there.is_kept().await);
        there.admin_takes(by_group).await;
        assert!(there.is_kept().await);
        // The app onto a group that they are in.
        there.to_the_group().await;
        assert!(!there.is_kept().await);
    }

    #[tokio::test]
    async fn what_a_plan_takes_is_kept_as_what_an_admin_takes() {
        let there = there().await;
        let given = there.by_name().await;
        let ways = vec![given.as_uuid()];
        let taken = there.fixture.store.in_organization(there.id, |mut tx| {
            let ways = ways.clone();
            async move {
                sqlx::query("SELECT take_ways('access', $1, ARRAY[NULL::uuid])")
                    .bind(&ways)
                    .execute(tx.connection())
                    .await?;
                Ok((tx, ()))
            }
        });
        taken.await.unwrap();
        assert!(there.is_kept().await);
    }

    #[tokio::test]
    async fn whoever_was_ended_there_and_comes_back_has_it_only_from_somebody_there() {
        let there = there().await;
        there.by_name().await;
        let (store, a) = (&there.fixture.store, &there.fixture.a);
        let ended = store.end_membership(&there.admin, there.robin, now());
        ended.await.unwrap();
        assert!(there.is_kept().await);
        // Their address is one that somebody left with.
        let invited = store
            .invite_to_app(&there.key, &there.invitation(), now())
            .await;
        let refused = Err(Error::Management(Failure::TheirAdminDecides));
        assert_eq!(invited.map(drop), refused);
        // Their organization takes them back, without the app.
        let link = *there.invitation().link.hash.first_chunk::<32>().unwrap();
        let back = NewInvitation {
            address: ADDRESS.to_owned(),
            name: None,
            role: Role::Member,
            groups: Vec::new(),
            link: NewLink {
                hash: link,
                letter: None,
                handed: false,
            },
        };
        store
            .invite(&there.admin, &back, None, now())
            .await
            .unwrap();
        let person = full(store, a.member.person, a.member.session).await;
        joins(store, link, &person, None).await.unwrap();
        assert!(there.is_kept().await);
        there.key_is_refused().await;
        there.by_name().await;
        there.key_may_give().await;
    }

    /// A group of many is taken in one statement for all of them. `HALLKEEP_MANY` says how many to try it with:
    /// with the 100,000 of `scripts/large` it takes a few seconds.
    #[tokio::test]
    async fn a_large_group_is_kept_in_one_statement() {
        let many: usize =
            std::env::var("HALLKEEP_MANY").map_or(2_000, |many| many.parse().unwrap());
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        fixture.many_open_many(many, 0).await;
        // `a` was made for `b`'s app, which the group has.
        let made_for = format!(
            "SET session_replication_role = replica;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title,
                made_for_app)
            VALUES ('{0}', '{1}', '{2}', 'B', true);
            INSERT INTO access (id, organization_id, app_id, group_id)
            VALUES (gen_random_uuid(), '{2}', '{1}', '{3}');
            ANALYZE",
            b.organization,
            b.app,
            a.organization,
            a.group.as_uuid(),
        );
        fixture.database.run(made_for).await;
        let admin = Acting::operator(a.organization);
        let begun = std::time::Instant::now();
        let removed = store.remove_group(&admin, &Ref::Id(a.group)).await;
        removed.unwrap();
        println!("{many} more in the group: removed in {:?}", begun.elapsed());
        let kept = "SELECT count(*) FROM app_access_taken t WHERE EXISTS (
            SELECT FROM public.many m WHERE m.member = t.membership_id)";
        assert_eq!(fixture.database.value(kept).await, many.to_string());
    }

    /// The invitations that the key causes count with the customers that are made in a day, and each is a line in
    /// the log of the app's organization, with no address.
    #[tokio::test]
    async fn the_letters_of_the_key_count_with_the_customers_of_a_day() {
        let there = there().await;
        let (store, a) = (&there.fixture.store, &there.fixture.a);
        // The customer that was made counts, and two more may be written to.
        let few = store.with_letters_a_day(3);
        let to = |address: &str| InvitesToApp {
            address: address.to_owned(),
            address_mark: [address.as_bytes()[0]; 32],
            ..there.invitation()
        };
        for address in ["one@example.com", "two@example.com"] {
            few.invite_to_app(&there.key, &to(address), now())
                .await
                .unwrap();
        }
        let third = few
            .invite_to_app(&there.key, &to("three@example.com"), now())
            .await;
        let too_many = InvitationFailure::TooManyLetters(3);
        assert_eq!(third.map(drop), Err(too_many.into()));
        // Nor is a customer made any more.
        let operator = Acting::operator(a.organization);
        let mut new = customer(a.app, 2);
        let id = JobId::new();
        new.link.letter = Some(Letter {
            job: NewJob {
                id,
                whose: Whose::Organization(new.id),
                app: None,
                key: id.to_string(),
                work: Work::SendMail,
                sealed: Some(vec![1]),
            },
            through: MailRoute::Installation,
        });
        let made = few.make_customer(&operator, &new, None, now()).await;
        assert_eq!(
            made.map(drop),
            Err(InvitationFailure::TooManyLetters(3).into())
        );
        let logged = format!(
            "SELECT string_agg(details::text, ' ') FROM audit_log
            WHERE organization_id = '{}' AND kind = 'customer_invited'",
            a.organization
        );
        let logged = there.fixture.database.value(logged).await;
        assert!(!logged.contains("@"), "{logged}");
        assert_eq!(logged.matches(&there.id.to_string()).count(), 2, "{logged}");
    }

    /// What the key takes is not kept, and a role of the app that its owner removes is not either.
    #[tokio::test]
    async fn what_the_key_takes_it_may_give_back() {
        let there = there().await;
        let store = &there.fixture.store;
        there.by_name().await;
        store.take_app(&there.key, there.robin).await.unwrap();
        assert!(!there.is_kept().await);
        there.key_may_give().await;
    }

    /// Refusal R58: the key is asked by the address that it has, and somebody whom an admin ended can have
    /// another, or had theirs changed. Its invitation brings them back by neither. The key is not told, and an
    /// admin of the customer who sends it again makes it their own.
    #[tokio::test]
    async fn an_invitation_of_the_key_brings_back_nobody_who_was_ended() {
        for (renamed, written) in [(false, "robin.home@example.com"), (true, ADDRESS)] {
            let there = there().await;
            there.by_name().await;
            let (store, a) = (&there.fixture.store, &there.fixture.a);
            if renamed {
                let sql = format!(
                    "UPDATE memberships SET address = 'robin.new@example.com' WHERE id = '{}'",
                    there.robin.as_uuid()
                );
                there.fixture.database.run(sql).await;
            }
            let ended = store.end_membership(&there.admin, there.robin, now()).await;
            ended.unwrap();
            let new = InvitesToApp {
                address: written.to_owned(),
                ..there.invitation()
            };
            let answered = store.invite_to_app(&there.key, &new, now()).await;
            assert!(answered.is_ok(), "{written}: {:?}", answered.err());
            let person = full(store, a.member.person, a.member.session).await;
            let joined = joins(store, new.link.hash, &person, None).await;
            assert_eq!(joined, Ok(Accepted::LinkOver), "{written}");
            let has = format!(
                "SELECT format('%s %s', (SELECT count(*) FROM memberships WHERE id = '{0}' AND ended_at IS NULL),
                    (SELECT count(*) FROM app_access_taken WHERE membership_id = '{0}'))",
                there.robin.as_uuid()
            );
            assert_eq!(there.fixture.database.value(has).await, "0 1", "{written}");

            let id = format!(
                "SELECT id FROM invitations WHERE organization_id = '{}' AND address = '{written}'
                    AND revoked_at IS NULL",
                there.id
            );
            let id = there.fixture.database.value(id).await;
            let id = InvitationId::from_uuid(id.parse().unwrap());
            let link = NewLink {
                hash: [81; 32],
                letter: None,
                handed: false,
            };
            let again = store.invite_again(&there.admin, id, &link, now()).await;
            again.unwrap();
            let joined = joins(store, link.hash, &person, None).await;
            assert_eq!(joined, Ok(Accepted::Joined), "{written}");
        }
    }

    /// The same for whoever shows an address by signing up, who belongs nowhere any more and has it as their own.
    #[tokio::test]
    async fn an_invitation_of_the_key_does_not_take_in_an_ended_person_who_signs_up() {
        let there = there().await;
        let sql = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at) VALUES (gen_random_uuid(), '{0}', '{ADDRESS}', now());
            UPDATE memberships SET address = 'robin.work@example.com' WHERE id = '{1}';
            UPDATE memberships SET ended_at = now() WHERE person_id = '{0}'",
            there.fixture.a.member.person.as_uuid(),
            there.robin.as_uuid()
        );
        there.fixture.database.run(sql).await;
        let store = &there.fixture.store;
        let invited = store
            .invite_to_app(&there.key, &there.invitation(), now())
            .await;
        invited.unwrap();
        let was_there = store.in_organization(there.id, |tx| async move {
            let (tx, brought) = tx.brought_by(ADDRESS, None, now()).await?;
            Ok((tx, matches!(brought, ByAddress::WasThere)))
        });
        assert!(was_there.await.unwrap());
    }

    /// Refusal R58: what the key is answered is the same of whoever left the customer as of whoever never had
    /// the app there, or lost it.
    #[tokio::test]
    async fn the_key_does_not_learn_who_left() {
        let there = there().await;
        let store = &there.fixture.store;
        let ended = store.end_membership(&there.admin, there.robin, now()).await;
        ended.unwrap();
        for member in [there.robin, MembershipId::new()] {
            let taken = store.take_app(&there.key, member).await;
            assert_eq!(taken, Err(missing(Thing::Access)));
        }
        let given = store.give_app(&there.key, there.robin, None).await;
        let refused = Error::Management(Failure::TheirAdminDecides);
        assert_eq!(given.map(drop), Err(refused));
        let given = store.give_app(&there.key, MembershipId::new(), None).await;
        assert_eq!(given.map(drop), Err(missing(Thing::Person)));
    }

    /// Refusal R58: an address that the customer's admin invited to something other than the app.
    #[tokio::test]
    async fn the_key_does_not_learn_of_the_customers_own_invitations() {
        let there = there().await;
        let store = &there.fixture.store;
        let own = NewInvitation {
            address: "kim@example.com".to_owned(),
            name: None,
            role: Role::Member,
            groups: Vec::new(),
            link: NewLink {
                hash: [82; 32],
                letter: None,
                handed: false,
            },
        };
        let invited = store.invite(&there.admin, &own, None, now()).await;
        invited.unwrap();
        let new = InvitesToApp {
            address: own.address.clone(),
            ..there.invitation()
        };
        let answered = store.invite_to_app(&there.key, &new, now()).await;
        let refused = Error::Management(Failure::TheirAdminDecides);
        assert_eq!(answered.map(drop), Err(refused));
    }

    /// Refusal R58: whoever was ended is not taken in by the key's invitation as somebody new, at an address that they
    /// have shown to be theirs. Nor where they belong to another organization still, and the customer's own mail server
    /// sent the letter, which shows nothing.
    #[tokio::test]
    async fn an_invitation_of_the_key_takes_in_no_ended_person_as_somebody_new() {
        for (renamed, written, admins, stays_elsewhere, by_mail) in [
            (false, "robin.home@example.com", false, false, true),
            (true, ADDRESS, false, false, true),
            (false, "robin.home@example.com", true, false, true),
            (false, "robin.home@example.com", false, true, true),
            (false, "robin.home@example.com", false, true, false),
            (true, ADDRESS, false, true, false),
        ] {
            let there = there().await;
            let store = &there.fixture.store;
            let person = there.fixture.a.member.person.as_uuid();
            let shown = format!(
                "INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (gen_random_uuid(), '{person}', '{written}', now())"
            );
            there.fixture.database.run(shown).await;
            if renamed {
                let sql = format!(
                    "UPDATE memberships SET address = 'robin.new@example.com' WHERE id = '{}'",
                    there.robin.as_uuid()
                );
                there.fixture.database.run(sql).await;
            }
            let ended = store.end_membership(&there.admin, there.robin, now()).await;
            ended.unwrap();
            let everywhere = format!(
                "UPDATE memberships SET ended_at = now() WHERE person_id = '{person}' AND ended_at IS NULL"
            );
            if !stays_elsewhere {
                there.fixture.database.run(everywhere).await;
            }
            let letter = |hash: u8| {
                let id = JobId::new();
                let job = NewJob {
                    id,
                    whose: Whose::Organization(there.id),
                    app: None,
                    key: id.to_string(),
                    work: Work::SendMail,
                    sealed: Some(vec![1]),
                };
                let through = MailRoute::Installation;
                NewLink {
                    hash: [hash; 32],
                    letter: by_mail.then_some(Letter { job, through }),
                    handed: false,
                }
            };
            let new = InvitesToApp {
                address: written.to_owned(),
                link: letter(83),
                ..there.invitation()
            };
            let invited = store.invite_to_app(&there.key, &new, now()).await;
            invited.unwrap();
            let mut link = new.link.hash;
            if admins {
                let id = format!(
                    "SELECT id FROM invitations WHERE organization_id = '{}' AND address = '{written}'",
                    there.id
                );
                let id = there.fixture.database.value(id).await;
                let id = InvitationId::from_uuid(id.parse().unwrap());
                let again = letter(84);
                let sent = store.invite_again(&there.admin, id, &again, now()).await;
                sent.unwrap();
                link = again.hash;
            }
            let new = NewPerson {
                id: PersonId::new(),
                name: "Robin".to_owned(),
                parts: NameParts::default(),
                means: NewMeans::Passkey(NewPasskey {
                    credential_id: vec![7; 16],
                    credential: r#"{"counter": 1}"#.to_owned(),
                    name: "First".to_owned(),
                }),
            };
            let joined = store.join_as_new(link, &new, now()).await;
            let expected = if admins {
                Accepted::Joined
            } else {
                Accepted::LinkOver
            };
            let case = format!("{written} {admins} {stays_elsewhere} {by_mail}");
            assert_eq!(joined, Ok(expected), "{case}");
            if !admins {
                // Nor somebody else who is signed in and has the link.
                let other = &there.fixture.b.admin;
                let other = full(store, other.person, other.session).await;
                let joined = joins(store, link, &other, None).await;
                assert_eq!(joined, Ok(Accepted::LinkOver), "{case}");
            }
        }
    }

    /// Refusal R58: nor by an address that the customer had written down for them before, and that they never showed. The
    /// app still knows them by it. Not when the log is gone either, only when an owner has taken out their name.
    #[tokio::test]
    async fn an_invitation_of_the_key_takes_in_nobody_who_was_ended_by_an_earlier_address() {
        for (meanwhile, expected) in [
            ("nothing", Accepted::LinkOver),
            ("the log is gone", Accepted::LinkOver),
            ("another change", Accepted::LinkOver),
            ("an admin sends it again", Accepted::Joined),
            ("the name is taken out", Accepted::Joined),
        ] {
            let there = there().await;
            let (store, database) = (&there.fixture.store, &there.fixture.database);
            let address = "Kim@example.com";
            let link = |hash: u8| NewLink {
                hash: [hash; 32],
                letter: None,
                handed: false,
            };
            let kim = |id: u8| NewPerson {
                id: PersonId::new(),
                name: "Kim".to_owned(),
                parts: NameParts::default(),
                means: NewMeans::Passkey(NewPasskey {
                    credential_id: vec![id; 16],
                    credential: r#"{"counter": 1}"#.to_owned(),
                    name: "First".to_owned(),
                }),
            };
            // By a link that was passed on by hand, or sent by the customer's own mail server.
            let new = NewInvitation {
                address: address.to_owned(),
                name: None,
                role: Role::Member,
                groups: Vec::new(),
                link: link(51),
            };
            store.invite(&there.admin, &new, None, now()).await.unwrap();
            let joined = store.join_as_new([51; 32], &kim(61), now()).await;
            assert_eq!(joined, Ok(Accepted::Joined));
            let place = format!("SELECT id FROM memberships WHERE address = '{address}'");
            let place = database.value(place).await;
            let place = MembershipId::from_uuid(place.parse().unwrap());
            let becomes = async |address: &str| {
                let change = hallkeep_core::MemberChange {
                    address: Some(address.to_owned()),
                    ..Default::default()
                };
                let changed = store.change_person(&there.admin, place, None, &change);
                changed.await.unwrap();
            };
            becomes("kim.lind@example.com").await;
            if meanwhile == "another change" {
                becomes("kim@elsewhere.example").await;
            }
            let ended = store.end_membership(&there.admin, place, now()).await;
            ended.unwrap();
            match meanwhile {
                "the log is gone" => {
                    let gone = "SET session_replication_role = replica; DELETE FROM audit_log_about; DELETE FROM audit_log";
                    database.run(gone).await;
                }
                "the name is taken out" => {
                    let gone = format!(
                        "UPDATE memberships SET name = 'somebody who left', address = 'removed@invalid',
                            name_removed_at = now() WHERE id = '{}'",
                        place.as_uuid()
                    );
                    database.run(gone).await;
                }
                _ => {}
            }
            let new = InvitesToApp {
                address: address.to_lowercase(),
                link: link(52),
                ..there.invitation()
            };
            // The key is not told.
            store.invite_to_app(&there.key, &new, now()).await.unwrap();
            let mut hash = 52;
            if meanwhile == "an admin sends it again" {
                let id = format!(
                    "SELECT id FROM invitations WHERE organization_id = '{}' AND used_at IS NULL
                        AND address = 'kim@example.com'",
                    there.id
                );
                let id = database.value(id).await;
                let id = InvitationId::from_uuid(id.parse().unwrap());
                let sent = store.invite_again(&there.admin, id, &link(53), now()).await;
                sent.unwrap();
                hash = 53;
            }
            let other = &there.fixture.b.admin;
            if expected == Accepted::LinkOver {
                let other = full(store, other.person, other.session).await;
                let joined = joins(store, [hash; 32], &other, None).await;
                assert_eq!(joined, Ok(Accepted::LinkOver), "{meanwhile}");
            }
            let joined = store.join_as_new([hash; 32], &kim(62), now()).await;
            assert_eq!(joined, Ok(expected), "{meanwhile}");
        }
    }

    /// The key is ended, the app closed there, the app turned off or the customer ended while a change of the key
    /// waits for its turn: the change is asked again and does nothing.
    #[tokio::test]
    async fn what_happens_while_a_change_of_the_key_waits_stops_it() {
        let customer = Error::Management(Failure::NotFound(Thing::Customer));
        for what in [
            "key ended",
            "app off",
            "closed",
            "not made for it",
            "customer ended",
        ] {
            let there = there().await;
            there.by_name().await;
            let (store, id) = (&patient(&there.fixture.store), there.id);
            let app = there.fixture.a.app.as_uuid();
            let database = &there.fixture.database;
            let mut holds = database.superuser().await;
            let hold =
                format!("BEGIN; SELECT FROM organizations WHERE id = '{id}' FOR NO KEY UPDATE");
            holds.execute(AssertSqlSafe(hold)).await.unwrap();

            let other = InvitesToApp {
                address: "new@example.com".to_owned(),
                ..there.invitation()
            };
            let invites = tokio::spawn({
                let (store, key) = (store.clone(), there.key.clone());
                async move { store.invite_to_app(&key, &other, now()).await.map(drop) }
            });
            let waiting = "SELECT count(*) FROM pg_stat_activity
                WHERE datname = current_database() AND wait_event_type = 'Lock'";
            let held = async || database.value(waiting).await == "1";
            until("the change waits", held).await;
            let gives = tokio::spawn({
                let (store, key, robin) = (store.clone(), there.key.clone(), there.robin);
                async move { store.give_app(&key, robin, None).await.map(drop) }
            });
            let takes = tokio::spawn({
                let (store, key, robin) = (store.clone(), there.key.clone(), there.robin);
                async move { store.take_app(&key, robin).await }
            });
            // Each waits for the database or for its turn.
            let all = async || {
                let locked: usize = database.value(waiting).await.parse().unwrap();
                let turns = &store.turns;
                locked + turns.changes_waiting(id.as_uuid()) + turns.waiting(id.as_uuid()) == 3
            };
            until("all three wait", all).await;

            let (sql, refused) = match what {
                "key ended" => (
                    format!(
                        "UPDATE keys SET ended_at = now() WHERE id = '{}'",
                        there.key.key().as_uuid()
                    ),
                    Error::NotAllowed(NotAllowed::Permission),
                ),
                "app off" => (
                    format!("UPDATE apps SET disabled_at = now() WHERE id = '{app}'"),
                    Error::Management(Failure::CustomerAppOff),
                ),
                "closed" => (
                    format!("DELETE FROM app_organizations WHERE served_organization_id = '{id}'"),
                    customer.clone(),
                ),
                "not made for it" => (
                    format!(
                        "SET session_replication_role = replica;
                        UPDATE app_organizations SET made_for_app = false WHERE served_organization_id = '{id}';
                        SET session_replication_role = origin"
                    ),
                    customer.clone(),
                ),
                _ => (
                    format!("INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{id}', now())"),
                    Error::Ended,
                ),
            };
            database.run(sql).await;
            let rows = format!(
                "SELECT concat((SELECT string_agg(t::text, ' ' ORDER BY id) FROM access t
                    WHERE organization_id = '{id}'), (SELECT count(*) FROM audit_log),
                    (SELECT count(*) FROM invitations), (SELECT count(*) FROM jobs))"
            );
            let before = database.value(rows.clone()).await;
            holds.execute("COMMIT").await.unwrap();
            for change in [invites, gives, takes] {
                assert_eq!(change.await.unwrap(), Err(refused.clone()), "{what}");
            }
            assert_eq!(database.value(rows).await, before, "{what}");
        }
    }

    /// Refusal R58: who signed up at the customer and waits for a yes there is not let in by the key, before an
    /// admin's no and after it, and what they asked for stays open.
    #[tokio::test]
    async fn the_key_lets_in_nobody_who_waits_or_was_told_no() {
        for told_no in [false, true] {
            let there = there().await;
            let a = &there.fixture.a;
            let robin = there.robin.as_uuid();
            let id = AccessRequestId::new();
            let waits = format!(
                "UPDATE memberships SET is_stranger = true WHERE id = '{robin}';
                INSERT INTO access_requests
                    (organization_id, id, app_id, membership_id, person_id, created_at, expires_at)
                VALUES ('{}', '{}', '{}', '{robin}', '{}', now(), now() + interval '9 days')",
                there.id,
                id.as_uuid(),
                a.app,
                a.member.person.as_uuid()
            );
            there.fixture.database.run(waits).await;
            if told_no {
                let no = Answer::No { reason: None };
                let store = &there.fixture.store;
                let answered = store
                    .answer_access_request(&there.admin, id, &no, now())
                    .await;
                answered.unwrap();
            }
            there.key_is_refused().await;
            let has = format!(
                "SELECT format('%s %s %s', (SELECT count(*) FROM access WHERE membership_id = '{robin}'),
                    (SELECT count(*) FROM access_requests WHERE membership_id = '{robin}'),
                    (SELECT is_stranger FROM memberships WHERE id = '{robin}'))"
            );
            let is = there.fixture.database.value(has).await;
            assert_eq!(is, if told_no { "0 0 t" } else { "0 1 t" }, "{told_no}");
            // With the app from an admin there, the key may again.
            there.by_name().await;
            there.key_may_give().await;
        }
    }

    /// Refusal R58: where new people wait for a yes of an admin there, the key invites nobody new past it.
    #[tokio::test]
    async fn where_new_people_wait_the_key_invites_nobody_new() {
        let there = there().await;
        let (store, a) = (&there.fixture.store, &there.fixture.a);
        let waits = |waits: bool| {
            format!(
                "SET session_replication_role = replica;
                INSERT INTO sign_ups (organization_id, app_id, into_organization_id, on_since, waits)
                VALUES ('{}', '{}', '{}', now(), {waits}) ON CONFLICT (organization_id, app_id)
                    DO UPDATE SET into_organization_id = excluded.into_organization_id, on_since = now(),
                        waits = excluded.waits",
                a.organization, a.app, there.id
            )
        };
        let new = |address: &str| InvitesToApp {
            address: address.to_owned(),
            ..there.invitation()
        };
        there.fixture.database.run(waits(true)).await;
        let refused = store
            .invite_to_app(&there.key, &new("kim@example.com"), now())
            .await;
        let decides = Err(Error::Management(Failure::TheirAdminDecides));
        assert_eq!(refused.map(drop), decides);
        let made = "SELECT count(*) FROM invitations WHERE address = 'kim@example.com'";
        assert_eq!(there.fixture.database.value(made).await, "0");
        // Who belongs there already is nobody new.
        there.key_may_give().await;
        there.fixture.database.run(waits(false)).await;
        let invited = store
            .invite_to_app(&there.key, &new("kim@example.com"), now())
            .await;
        invited.unwrap();
    }

    /// Refusal R58: an invitation of the key that is out already gives the app neither after an admin's no nor
    /// after the app was taken. Who belongs there uses no invitation, by the link or by signing up.
    #[tokio::test]
    async fn an_invitation_that_is_out_gives_a_member_nothing() {
        for told_no in [false, true] {
            let there = there().await;
            let (store, a) = (&there.fixture.store, &there.fixture.a);
            let second = InvitesToApp {
                address: "robin.home@example.com".to_owned(),
                ..there.invitation()
            };
            let invited = store.invite_to_app(&there.key, &second, now()).await;
            invited.unwrap();
            if told_no {
                let sql = format!(
                    "UPDATE memberships SET is_stranger = true WHERE id = '{}'",
                    there.robin.as_uuid()
                );
                there.fixture.database.run(sql).await;
            } else {
                let given = there.by_name().await;
                there.admin_takes(given).await;
            }
            let person = full(store, a.member.person, a.member.session).await;
            let joined = joins(store, second.link.hash, &person, None).await;
            assert_eq!(joined, Ok(Accepted::MemberAlready), "{told_no}");
            let has = format!(
                "SELECT count(*) FROM access WHERE membership_id = '{}'",
                there.robin.as_uuid()
            );
            assert_eq!(there.fixture.database.value(has).await, "0", "{told_no}");
        }
    }

    /// Refusal R58: a no at the customer is as good as a taking, and while somebody's asking is open there the key
    /// does not answer it. That holds for a member as for whoever signed up from outside, also with another app.
    #[tokio::test]
    async fn the_key_gives_nobody_what_they_asked_for() {
        for (stranger, told_no) in [(false, false), (false, true), (true, false), (true, true)] {
            for invites in [false, true] {
                let case = (stranger, told_no, invites);
                let there = there().await;
                let (store, app) = (&there.fixture.store, there.fixture.a.app);
                let robin = there.robin.as_uuid();
                let id = there.asks().await;
                if stranger {
                    let b = &there.fixture.b;
                    let sql = format!(
                        "UPDATE memberships SET is_stranger = true WHERE id = '{robin}';
                        SET session_replication_role = replica;
                        INSERT INTO app_organizations
                            (organization_id, app_id, served_organization_id, owner_title, made_for_app)
                        VALUES ('{}', '{}', '{}', 'B', false)",
                        b.organization, b.app, there.id
                    );
                    there.fixture.database.run(sql).await;
                    let to = Holder::Person(there.robin);
                    let other = Ref::Id(b.app);
                    let given = store.grant(&there.admin, &other, &to, None, None, now());
                    drop(given.await.unwrap());
                }
                if told_no {
                    let no = Answer::No { reason: None };
                    let answered = store
                        .answer_access_request(&there.admin, id, &no, now())
                        .await;
                    answered.unwrap();
                }
                let done = if invites {
                    let new = there.invitation();
                    let done = store.invite_to_app(&there.key, &new, now()).await;
                    done.map(drop)
                } else {
                    let done = store.give_app(&there.key, there.robin, None).await;
                    done.map(drop)
                };
                let decides = Err(Error::Management(Failure::TheirAdminDecides));
                assert_eq!(done, decides, "{case:?}");
                let has = format!(
                    "SELECT format('%s %s %s',
                    (SELECT count(*) FROM access WHERE membership_id = '{robin}' AND app_id = '{app}'),
                    (SELECT count(*) FROM access_requests WHERE membership_id = '{robin}'),
                    (SELECT count(*) FROM app_access_taken WHERE membership_id = '{robin}'))"
                );
                let is = there.fixture.database.value(has).await;
                assert_eq!(is, if told_no { "0 0 1" } else { "0 1 0" }, "{case:?}");
                // A person there gives the app, by name or by a group, and the key may again.
                if invites {
                    there.by_name().await;
                } else {
                    there.joins_the_group().await;
                    there.to_the_group().await;
                }
                assert!(!there.is_kept().await, "{case:?}");
                there.key_may_give().await;
            }
        }
    }

    /// Refusal R58: a no and a giving by the key at the same moment, from two copies of the program, in both
    /// orders. Whichever is second waits for the first and sees it.
    #[tokio::test]
    async fn a_no_and_a_giving_at_the_same_moment_give_nothing() {
        for no_first in [true, false] {
            let there = there().await;
            let id = there.asks().await;
            let database = &there.fixture.database;
            let mut holds = database.superuser().await;
            let hold = format!(
                "BEGIN; SELECT FROM organizations WHERE id = '{}' FOR NO KEY UPDATE",
                there.id
            );
            holds.execute(AssertSqlSafe(hold)).await.unwrap();

            let waiting = "SELECT count(*) FROM pg_stat_activity
                WHERE datname = current_database() AND wait_event_type = 'Lock'";
            let says_no = {
                let (store, admin) = (patient(&there.fixture.store), there.admin.clone());
                async move {
                    let no = Answer::No { reason: None };
                    let done = store.answer_access_request(&admin, id, &no, now()).await;
                    done.map(drop)
                }
            };
            let gives = {
                let other = patient(&open(&database.url()).await);
                let (key, robin) = (there.key.clone(), there.robin);
                async move { other.give_app(&key, robin, None).await.map(drop) }
            };
            let waits = async |many: &'static str| database.value(waiting).await == many;
            let (says_no, gives) = if no_first {
                let says_no = tokio::spawn(says_no);
                until("the no waits", async || waits("1").await).await;
                (says_no, tokio::spawn(gives))
            } else {
                let gives = tokio::spawn(gives);
                until("the giving waits", async || waits("1").await).await;
                (tokio::spawn(says_no), gives)
            };
            until("both wait", async || waits("2").await).await;
            holds.execute("COMMIT").await.unwrap();

            assert_eq!(says_no.await.unwrap(), Ok(()), "{no_first}");
            let decides = Err(Error::Management(Failure::TheirAdminDecides));
            assert_eq!(gives.await.unwrap(), decides, "{no_first}");
            let has = format!(
                "SELECT count(*) FROM access WHERE membership_id = '{}'",
                there.robin.as_uuid()
            );
            assert_eq!(database.value(has).await, "0", "{no_first}");
        }
    }

    /// Refusals R57 and R58: nor by signing up, whatever invitation from before is open for it. One that an admin has made
    /// since brings them in.
    #[tokio::test]
    async fn nobody_who_was_ended_signs_up_by_an_earlier_address() {
        for (invited, expected) in [
            ("not", SignedUp::HasLeft),
            ("by the key", SignedUp::HasLeft),
            ("before, as an owner", SignedUp::HasLeft),
            (
                "since",
                SignedUp::Joined(OrganizationId::from_uuid(Uuid::nil())),
            ),
        ] {
            let there = there().await;
            let (store, database) = (&there.fixture.store, &there.fixture.database);
            let (app, address) = (there.fixture.a.app, "robin.first@example.com");
            for address in [address, ADDRESS] {
                let robin = there.robin.as_uuid();
                let becomes =
                    format!("UPDATE memberships SET address = '{address}' WHERE id = '{robin}'");
                database.run(becomes).await;
            }
            let invites = async |role: Role| {
                let new = NewInvitation {
                    address: address.to_owned(),
                    name: None,
                    role,
                    groups: Vec::new(),
                    link: there.invitation().link,
                };
                let made = store.invite(&there.admin, &new, None, now()).await;
                made.unwrap();
            };
            if invited.starts_with("before") {
                invites(Role::Owner).await;
            }
            let ended = store.end_membership(&there.admin, there.robin, now()).await;
            ended.unwrap();
            match invited {
                "by the key" => {
                    let new = InvitesToApp {
                        address: address.to_owned(),
                        ..there.invitation()
                    };
                    store.invite_to_app(&there.key, &new, now()).await.unwrap();
                }
                "since" => invites(Role::Member).await,
                _ => {}
            }
            let to = SignsUpTo::Customer(there.id);
            opens_to(&there.fixture, app, &to).await;
            // Somebody who is signed in here and has shown it is told the same, on the page and by the button.
            let other = &there.fixture.b.admin;
            let theirs = format!(
                "INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (gen_random_uuid(), '{}', '{address}', now())",
                other.person.as_uuid()
            );
            let expected = match expected {
                SignedUp::Joined(_) => SignedUp::Joined(there.id),
                other => other,
            };
            if expected == SignedUp::HasLeft {
                let by = full(store, other.person, other.session).await;
                // What of their own opens this, as the page says it while the address is not theirs yet.
                let page = store.asked_at_sign_up(&by, app, &to, address, [7; 32], now());
                let opens = page.await.unwrap().unwrap().joins.opens;
                let all: Vec<_> = opens.iter().map(|one| one.key()).collect();
                let keeps = Keeps {
                    shown: all.iter().cloned().collect(),
                    mine: all.into_iter().collect(),
                };
                database.run(theirs).await;
                let asked = store.asked_at_sign_up(&by, app, &to, address, [7; 32], now());
                let asked = asked.await.unwrap().err();
                assert_eq!(asked, Some(SignedUp::HasLeft), "{invited}");
                let who = WhoSignsUp::Known {
                    by: &by,
                    address,
                    browser: [7; 32],
                    keeps: &keeps,
                    passkey: None,
                };
                let done = store.sign_up(&signs(app, &to, who), now()).await;
                assert_eq!(done, Ok(SignedUp::HasLeft), "{invited}");
                database
                    .run(format!(
                        "DELETE FROM person_emails WHERE address = '{address}'"
                    ))
                    .await;
            }
            let shown = shown(store, app, address).await;
            assert_eq!(with(store, app, &to, shown).await, expected, "{invited}");
        }
    }
}
