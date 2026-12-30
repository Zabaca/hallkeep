//! Who holds which role inside Hallkeep, and the end of a membership. Every change is judged by
//! `core` from rows read in its own transaction, while no other change can happen in the
//! organization. So of two owners who remove each other at once, one is refused.

use std::collections::BTreeSet;

use hallkeep_core::{
    Acting, Actor, AgentId, Departure, Event, InvitationFilter, InvitationKind, KeyId, KeyLowered,
    MembershipId, Named, NotAllowed, OrganizationFailure, OrganizationId, Page, Permission,
    PersonId, Role, RoleChange, SessionId, Standing, Through, highest, within_key, within_makers,
    would_let_in,
};
use sqlx::Row;
use time::OffsetDateTime;
use tokio::time::Instant;
use uuid::Uuid;

use crate::access::role;
use crate::called::name_in;
use crate::departures::Done;
use crate::error::{Error, Result, Taken};
use crate::manage::{Judged, TakingAway};
use crate::scope::{InOrganization, Tx};
use crate::sessions::{hold, open_now};
use crate::tokens::Ended;

/// In whose name a membership ends: whoever asks for it, or whoever set the date that has come.
#[derive(Clone, Copy)]
pub(crate) struct EndOf {
    pub actor: Actor,
    /// What they ask through, so that the report says when their own key stops. The machine for a date.
    pub through: Through,
    /// The date on which the member was to leave.
    pub due: Option<OffsetDateTime>,
    /// When it was asked for. The report is read in a time that counts from then.
    pub asked: Instant,
}

/// The member that a change is about.
pub(crate) struct Whom {
    pub address: String,
    /// Since when they are back, when they had left before.
    pub back_since: Option<OffsetDateTime>,
    pub name: Named<MembershipId>,
    pub person: PersonId,
    pub held: BTreeSet<Role>,
}

/// The keys that work and go back to a member (`$1` the organization, `$2` the member), with what bounds each.
pub(crate) const KEYS_OF: &str =
    "SELECT k.id, k.read_only, a.id AS agent_id, a.name::text AS agent_name,
        r.key::text AS role, s.key::text AS agent_role
    FROM keys k
    JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
    JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
    JOIN memberships m ON m.organization_id = k.organization_id AND m.id = $2
    LEFT JOIN agents b ON b.organization_id = k.organization_id AND b.id = k.made_by_agent
    LEFT JOIN roles s ON s.organization_id = b.organization_id AND s.id = b.role_id
    WHERE k.organization_id = $1 AND coalesce(k.made_by_membership, k.goes_back_to) = $2
        AND k.ended_at IS NULL AND k.expires_at > clock_timestamp() AND a.ended_at IS NULL
        AND b.ended_at IS NULL AND k.created_at > coalesce(m.last_ended_at, '-infinity')
    ORDER BY k.id";

#[derive(sqlx::FromRow, serde::Deserialize)]
pub(crate) struct KeyRow {
    id: Uuid,
    read_only: bool,
    agent_id: Uuid,
    agent_name: String,
    role: String,
    agent_role: Option<String>,
}

/// Of these keys, those that do less once the highest role of their member is this.
pub(crate) fn lowered(
    rows: Vec<KeyRow>,
    whom: &Whom,
    now: Option<Role>,
) -> Result<Vec<KeyLowered>> {
    let mut lowered = Vec::new();
    for row in rows {
        let mut own = within_key(role(&row.role)?, row.read_only);
        if let Some(agent) = row.agent_role {
            own = own.min(role(&agent)?);
        }
        let role = within_makers(own, &[now]);
        if role != within_makers(own, &[Some(highest(&whom.held))]) {
            lowered.push(KeyLowered {
                id: KeyId::from_uuid(row.id),
                agent: Named {
                    id: AgentId::from_uuid(row.agent_id),
                    name: row.agent_name,
                },
                role,
            });
        }
    }
    Ok(lowered)
}

impl Tx<InOrganization> {
    pub async fn give_role(
        &mut self,
        _: &Judged,
        by: &Acting,
        to: MembershipId,
        role: Role,
    ) -> Result<()> {
        let whom = self.may_change(by, to, RoleChange::Give(role)).await?;
        let given = sqlx::query(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, $2, id FROM roles
            WHERE organization_id = $1 AND app_id IS NULL AND key = $3",
        )
        .bind(self.organization())
        .bind(to.as_uuid())
        .bind(role.as_str())
        .execute(self.connection())
        .await;
        let given = given.map_err(|error| match error.into() {
            Error::Taken(Taken::MemberRole) => OrganizationFailure::AlreadyHasRole.into(),
            other => other,
        })?;
        if given.rows_affected() == 0 {
            return Err(Error::Reference);
        }
        let could = whom
            .held
            .iter()
            .any(|one| one.may(Permission::ManageAccess));
        if role.may(Permission::ManageAccess) && !could {
            Box::pin(self.tell_new_admin(to)).await?;
        }
        let to = whom.name;
        self.record(by.actor(), &Event::RoleGiven { to, role })
            .await
    }

    pub async fn take_role(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        from: MembershipId,
        role: Role,
    ) -> Result<Vec<KeyLowered>> {
        let whom = self.may_change(by, from, RoleChange::Take(role)).await?;
        let taken = sqlx::query(
            "DELETE FROM membership_roles h USING roles r
            WHERE h.organization_id = $1 AND h.membership_id = $2
                AND r.organization_id = $1 AND r.id = h.role_id AND r.key = $3",
        )
        .bind(self.organization())
        .bind(from.as_uuid())
        .bind(role.as_str())
        .execute(self.connection())
        .await?;
        if taken.rows_affected() == 0 {
            return Err(OrganizationFailure::RoleNotHeld.into());
        }
        let mut left = whom.held.clone();
        left.remove(&role);
        let keys = self.keys_lowered(&whom, Some(highest(&left))).await?;
        let from = whom.name;
        self.record(by.actor(), &Event::RoleTaken { from, role })
            .await?;
        Ok(keys)
    }

    /// Ends a membership with all that rests on it: the sign-ins to apps, their codes and refresh
    /// tokens, what the organization's outside login proved, and the sessions of someone who belongs to
    /// no other organization. The organization is not told whether there were others.
    ///
    /// Roles, groups and access go too, so that someone who comes back begins with nothing. The
    /// database sees to all of this but the sessions.
    ///
    /// What they had is read before that, and the report of it is saved with the end.
    #[cfg(any(test, feature = "testing"))]
    pub async fn end_membership(
        mut self,
        _: &TakingAway,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> Result<(Self, Departure, Ended)> {
        let whom = self.may_change(by, id, RoleChange::End).await?;
        let of = EndOf {
            actor: by.actor(),
            through: by.through(),
            due: None,
            asked: Instant::now(),
        };
        self.end(whom, of, now).await
    }

    /// The end itself, once it has been judged.
    pub(crate) async fn end(
        mut self,
        whom: Whom,
        of: EndOf,
        now: OffsetDateTime,
    ) -> Result<(Self, Departure, Ended)> {
        let organization = OrganizationId::from_uuid(self.organization());
        let id = whom.name.id;
        self.ask_as(whom.person, hold(whom.person)).await?;
        // Before it ends, since whoever left has nothing any more.
        let has = self
            .what_ends(of.through, &whom, Done::Ends, of.asked)
            .await?;
        self.remember_taken(("membership", id.as_uuid(), None))
            .await?;
        sqlx::query("UPDATE memberships SET ended_at = $3 WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .bind(now)
            .execute(self.connection())
            .await?;
        let event = Event::MembershipEnded {
            member: whom.name,
            roles: whom.held,
            on_date: of.due,
        };
        self.record(of.actor, &event).await?;
        let departure = self.save_departure(of.actor, of.due, has, now).await?;
        // Whoever leaves by themselves may end the session that they do it with.
        self.confirm().await?;

        let mut tx = self.as_person(whom.person).await?;
        tx.part_with(organization, now).await?;
        let mut tx = tx.in_organization(organization).await?;
        // They could come back at once by an invitation that waited for them under this address.
        let open = InvitationFilter {
            state: Some(InvitationKind::Open),
            address: Some(departure.address.clone()),
        };
        let first = Page {
            after: None,
            limit: 100,
        };
        for one in tx.invitations(&open, &first, now).await?.items {
            tx.end_one(of.actor, &one, now).await?;
        }
        Ok((tx, departure, Ended::by_the_database()))
    }

    /// Reads who stands where, while nobody else changes it, and lets `core` judge.
    async fn may_change(
        &mut self,
        by: &Acting,
        id: MembershipId,
        change: RoleChange,
    ) -> Result<Whom> {
        // Whoever may not change anything learns nothing about who is here.
        let own = self.still_may(by, Permission::ManagePeople).await?;
        self.judge_change(own, by, id, change).await
    }

    /// The same for somebody whose role is known, also without a change.
    pub(crate) async fn judge_change(
        &mut self,
        own: Role,
        by: &Acting,
        id: MembershipId,
        change: RoleChange,
    ) -> Result<Whom> {
        let whom = self.member(id).await?.ok_or(Error::Reference)?;
        self.judge_whom(own, by, whom, change).await
    }

    /// The same once the member has been read.
    pub(crate) async fn judge_whom(
        &mut self,
        own: Role,
        by: &Acting,
        whom: Whom,
        change: RoleChange,
    ) -> Result<Whom> {
        let id = whom.name.id;
        // Another owner who is here right now has shown that they can get in. Not where owners are named: they may be here
        // by the outside login, and one has to be left who gets in while it is away.
        let is_here = own == Role::Owner
            && matches!(by.actor(), Actor::Person(person) if person != id)
            && self.rules(None).await?.rules.owners_with_passkey.is_empty();
        let standing = Standing {
            by: Some(own),
            held: whom.held.clone(),
            other_owner: is_here || self.has_other_owner(id).await?,
        };
        standing.allows(change)?;
        Ok(whom)
    }

    /// Looks again at whoever acts, in the transaction of what they are about to change, and says
    /// which role they have at this moment. Every change that someone asks for begins with this.
    ///
    /// It refuses who was let in to another organization, and whose session or key has ended since,
    /// whose membership has, whose session is not enough here any more, or who was disabled. A key is
    /// asked about its makers as well, and does no more than they may now.
    ///
    /// What it found holds until the change is saved, because the changes in an organization are made
    /// one at a time. So whoever has been told that a key, a role or a membership ended knows that
    /// nothing more is saved by it. The key and its agent are held as well, for whatever may end them by
    /// another way than this. A person's session and whether they are disabled belong to no
    /// organization, and whoever ends one of those waits for no change. So they are looked at again
    /// when this is saved, see [`Tx::confirm`].
    ///
    /// The order of the locks is the organization, the person, their session. Two organizations can
    /// still be in each other's way, when two people who belong to both end each other's memberships
    /// at once: Postgres notices after a second, and one of the two begins again.
    pub(crate) async fn still_may(&mut self, by: &Acting, permission: Permission) -> Result<Role> {
        let organization = self.organization();
        let role = if by.organization().as_uuid() != organization {
            None
        } else {
            self.hold().await?;
            match (by.actor(), by.through()) {
                (Actor::Person(id), Through::Session { person, session })
                    if self.is_enabled(person).await?
                        && self.ask_as(person, open_now(person, session)).await?
                        && self.is_let_in_by(person, session).await? =>
                {
                    self.is_by(person, Some(session));
                    let member = self.member(id).await?;
                    member.map(|by| highest(&by.held))
                }
                (Actor::Agent(_), Through::Key(key)) => {
                    self.word.key = Some(key);
                    let (role, person) = self.role_of_key(key).await?;
                    if let Some(person) = person {
                        self.is_by(person, None);
                    }
                    role
                }
                (Actor::Operator, Through::Machine) => Some(by.role()),
                _ => None,
            }
        };
        // On someone's word, no more than they may themselves.
        let role = role.map(|role| self.watched.within(role));
        role.filter(|role| role.may(permission))
            .ok_or_else(|| NotAllowed::Permission.into())
    }

    /// Whether what the session holds now is enough here still. An outside login takes along what it proved, and
    /// whoever turned it off has looked at what it stands behind: nothing may be added to that by somebody who
    /// waited meanwhile. Whoever does that holds the organization, so [`Tx::confirm`] does not ask again.
    async fn is_let_in_by(&mut self, person: PersonId, session: SessionId) -> Result<bool> {
        let organization = OrganizationId::from_uuid(self.organization());
        let rules = self.rules(None).await?.rules;
        let rules = self.rules_of(&rules, person).await?;
        let row = self.last_session_row(person, session).await?;
        let now = OffsetDateTime::now_utc();
        Ok(row.is_some_and(|row| would_let_in(&row, organization, &rules, now).is_ok()))
    }

    /// Waits until no other change is being made in this organization, and lets none begin. It can have ended
    /// meanwhile, and whoever ended it was told that nothing more is done in it.
    pub(crate) async fn hold(&mut self) -> Result<()> {
        sqlx::query("SELECT FROM organizations WHERE id = $1 FOR NO KEY UPDATE")
            .bind(self.organization())
            .execute(self.connection())
            .await?;
        self.has_not_ended().await
    }

    /// The same question as when it was entered, asked again.
    pub(crate) async fn has_not_ended(&mut self) -> Result<()> {
        sqlx::query("SELECT refuse_ended_organization($1)")
            .bind(self.organization())
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// What a key does now, with its agent's role and its makers' looked at, and the person it goes back
    /// to.
    pub(crate) async fn role_of_key(
        &mut self,
        key: KeyId,
    ) -> Result<(Option<Role>, Option<PersonId>)> {
        let role = self.role_by_key(key).await?;
        let (makers, person) = self.makers_of(key).await?;
        let role = role.and_then(|role| within_makers(role, &makers));
        Ok((role, person))
    }

    /// The keys that work and go back to someone, and do less now that this is their highest role, or
    /// that they left. Whether they are disabled is not said here, so it shows in nothing.
    pub(crate) async fn keys_lowered(
        &mut self,
        whom: &Whom,
        now: Option<Role>,
    ) -> Result<Vec<KeyLowered>> {
        let rows = sqlx::query_as::<_, KeyRow>(KEYS_OF)
            .bind(self.organization())
            .bind(whom.name.id.as_uuid())
            .fetch_all(self.connection())
            .await?;
        lowered(rows, whom, now)
    }

    /// Whether anyone but this member is an owner who can still act as one: not disabled, and with what
    /// the sign-in rules ask for. Either is not for the organization to know, so here it shows in
    /// nothing but this. While nobody can meet the rules, no owner stands out by them.
    pub(crate) async fn has_other_owner(&mut self, id: MembershipId) -> Result<bool> {
        let owners = self.owners(Some(id)).await?;
        let rules = self.rules(None).await?.rules;
        if rules.fault().is_some() {
            return Ok(!owners.is_empty());
        }
        for owner in owners {
            if self.is_counted_in(owner, &rules).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The owners who are not disabled, but for one. Nobody is told who these are.
    pub(crate) async fn owners(&mut self, but: Option<MembershipId>) -> Result<Vec<PersonId>> {
        let owners = self.owners_since(but).await?;
        Ok(owners.into_iter().map(|(owner, _)| owner).collect())
    }

    /// The same with when each joined or came back, whoever is here longest first.
    pub(crate) async fn owners_since(
        &mut self,
        but: Option<MembershipId>,
    ) -> Result<Vec<(PersonId, OffsetDateTime)>> {
        let owners: Vec<(Uuid, OffsetDateTime)> = sqlx::query_as(
            "SELECT m.person_id, greatest(m.created_at, m.came_back_at) AS since FROM memberships m
            JOIN membership_roles h ON h.organization_id = m.organization_id AND h.membership_id = m.id
            JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
            WHERE m.organization_id = $1 AND m.id IS DISTINCT FROM $2 AND m.ended_at IS NULL
                AND r.key = 'owner'
            ORDER BY since, m.id",
        )
        .bind(self.organization())
        .bind(but.map(MembershipId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        let mut enabled = Vec::new();
        for (owner, since) in owners {
            let owner = PersonId::from_uuid(owner);
            if self.is_enabled(owner).await? {
                enabled.push((owner, since));
            }
        }
        Ok(enabled)
    }

    async fn is_enabled(&mut self, person: PersonId) -> Result<bool> {
        let enabled = sqlx::query_scalar("SELECT disabled_at IS NULL FROM people WHERE id = $1");
        self.ask_as(person, enabled.bind(person.as_uuid())).await
    }

    /// Someone whose membership here has not ended.
    pub(crate) async fn member(&mut self, id: MembershipId) -> Result<Option<Whom>> {
        let row = sqlx::query(
            "SELECT m.name::text, m.person_id, m.address::text AS address, m.back_since, ARRAY(
                SELECT r.key::text FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = m.organization_id AND h.membership_id = m.id) AS held
            FROM memberships m
            WHERE m.organization_id = $1 AND m.id = $2 AND m.ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let held: Vec<String> = row.try_get("held")?;
        Ok(Some(Whom {
            address: row.try_get("address")?,
            back_since: row.try_get("back_since")?,
            name: Named {
                id,
                name: name_in(&row, "name")?,
            },
            person: PersonId::from_uuid(row.try_get("person_id")?),
            held: held
                .iter()
                .map(|name| role(name))
                .collect::<Result<_, _>>()?,
        }))
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Decision, KeyStorage, Missing, OrganizationId, Proven, Reason, SecondStep, Sessions,
        SignedInBy, decide_access, decide_inside, decide_key,
    };

    use super::*;
    use crate::Store;
    use crate::testing::{Fixture, Member};

    #[derive(Clone, Copy, Debug)]
    enum Do {
        Give(Role),
        Take(Role),
        End,
    }
    use Do::*;

    async fn change(
        store: &Store,
        organization: OrganizationId,
        by: &Acting,
        to: MembershipId,
        what: Do,
    ) -> Result<()> {
        let now = OffsetDateTime::now_utc();
        store
            .in_organization(organization, |mut tx| async move {
                // Each judges by itself as well.
                let taking = TakingAway::untold(Role::Owner);
                match what {
                    Give(role) => tx.give_role(&taking, by, to, role).await?,
                    Take(role) => drop(tx.take_role(&taking, by, to, role).await?),
                    End => tx = tx.end_membership(&taking, by, to, now).await?.0,
                }
                Ok((tx, ()))
            })
            .await
    }

    async fn acting(fixture: &Fixture, organization: OrganizationId, member: &Member) -> Acting {
        let now = OffsetDateTime::now_utc();
        let (person, session) = (member.person, member.session);
        decide_inside(&fixture.store, person, organization, session, now)
            .await
            .unwrap()
            .unwrap()
    }

    /// Roles held in organization A, as "name:role".
    async fn held(fixture: &Fixture) -> String {
        let sql = format!(
            "SELECT string_agg(m.name || ':' || r.key, ' ' ORDER BY m.name, r.key)
            FROM membership_roles h JOIN memberships m ON m.id = h.membership_id
            JOIN roles r ON r.id = h.role_id WHERE h.organization_id = '{}'",
            fixture.a.organization
        );
        fixture.database.value(sql).await
    }

    /// What was written since the fixture was made.
    async fn log(fixture: &Fixture) -> String {
        let sql = "SELECT string_agg(
                actor || ' ' || coalesce(actor_name, '-') || ' ' || kind || ' ' || details,
                E'\\n' ORDER BY id)
            FROM audit_log WHERE kind LIKE 'role%' OR kind LIKE 'membership%'";
        fixture.database.value(sql).await
    }

    const ABOVE: Result<()> = Err(Error::NotAllowed(NotAllowed::AboveOwnRole));
    const NOT_PERMITTED: Result<()> = Err(Error::NotAllowed(NotAllowed::Permission));
    const LAST_OWNER: Result<()> = Err(Error::NotAllowed(NotAllowed::LastOwner));

    #[tokio::test]
    async fn nobody_changes_a_role_above_their_own() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (org, member) = (a.organization, a.member.membership);
        let owner = a.shared.membership;
        let operator = Acting::operator(org);
        let made = change(store, org, &operator, owner, Give(Role::Owner)).await;
        assert_eq!(made, Ok(()));

        let admin = acting(&fixture, org, &a.admin).await;
        for (to, what) in [
            (member, Give(Role::Owner)),
            (a.admin.membership, Give(Role::Owner)),
            (owner, Take(Role::Owner)),
            (owner, End),
            // What else an owner holds is not for an admin either.
            (owner, Give(Role::Auditor)),
            (owner, Take(Role::Member)),
        ] {
            assert_eq!(change(store, org, &admin, to, what).await, ABOVE);
        }
        let nobody = acting(&fixture, org, &a.member).await;
        for by in [&nobody] {
            for what in [Give(Role::Member), Take(Role::Admin), End] {
                let to = a.admin.membership;
                assert_eq!(change(store, org, by, to, what).await, NOT_PERMITTED);
            }
        }
        let before = "admin:admin member:member shared:member shared:owner";
        assert_eq!(held(&fixture).await, before);

        for (to, what) in [
            (member, Give(Role::Admin)),
            (member, Take(Role::Admin)),
            (member, Give(Role::Auditor)),
        ] {
            assert_eq!(change(store, org, &admin, to, what).await, Ok(()));
        }
        let auditor = acting(&fixture, org, &a.member).await;
        assert_eq!(auditor.role(), Role::Auditor);
        let up = change(store, org, &auditor, member, Give(Role::Auditor)).await;
        assert_eq!(up, NOT_PERMITTED);
        let after = "admin:admin member:auditor member:member shared:member shared:owner";
        assert_eq!(held(&fixture).await, after);

        let named = |id: MembershipId, name: &str| format!(r#"{{"id": "{id}", "name": "{name}"}}"#);
        let (member, owner) = (named(member, "member"), named(owner, "shared"));
        assert_eq!(
            log(&fixture).await.lines().collect::<Vec<_>>(),
            [
                format!(r#"operator - role_given {{"to": {owner}, "role": "owner"}}"#),
                format!(r#"person admin role_given {{"to": {member}, "role": "admin"}}"#),
                format!(r#"person admin role_taken {{"from": {member}, "role": "admin"}}"#),
                format!(r#"person admin role_given {{"to": {member}, "role": "auditor"}}"#),
            ]
        );
    }

    #[tokio::test]
    async fn a_change_names_someone_here_and_a_role_that_fits() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let org = a.organization;
        let by = Acting::operator(org);
        for (to, what, refused) in [
            (b.member.membership, Give(Role::Admin), Error::Reference),
            (b.member.membership, End, Error::Reference),
            (a.ended.membership, Give(Role::Admin), Error::Reference),
            (a.ended.membership, End, Error::Reference),
            (
                a.member.membership,
                Take(Role::Admin),
                OrganizationFailure::RoleNotHeld.into(),
            ),
            (
                a.member.membership,
                Give(Role::Member),
                OrganizationFailure::AlreadyHasRole.into(),
            ),
        ] {
            assert_eq!(change(store, org, &by, to, what).await, Err(refused));
        }
        // Someone acting in B does nothing in A, whatever they are there.
        let elsewhere = Acting::operator(b.organization);
        let to = a.member.membership;
        let refused = change(store, org, &elsewhere, to, Give(Role::Admin)).await;
        assert_eq!(refused, NOT_PERMITTED);
        // Nor does an admin of B who also belongs to A, as a member.
        let admin_of_b = change(
            store,
            b.organization,
            &elsewhere,
            b.shared.membership,
            Give(Role::Admin),
        );
        assert_eq!(admin_of_b.await, Ok(()));
        let in_a = acting(&fixture, org, &a.shared).await;
        let refused = change(store, org, &in_a, to, Give(Role::Auditor)).await;
        assert_eq!(refused, NOT_PERMITTED);
    }

    /// The role that counts is the one held when the change is made.
    #[tokio::test]
    async fn someone_who_lost_their_role_meanwhile_changes_nothing() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let org = a.organization;
        let operator = Acting::operator(org);
        let to = a.member.membership;
        for what in [Take(Role::Admin), End] {
            let admin = acting(&fixture, org, &a.admin).await;
            let lost = change(store, org, &operator, a.admin.membership, what).await;
            assert_eq!(lost, Ok(()));
            let refused = change(store, org, &admin, to, Give(Role::Auditor)).await;
            assert_eq!(refused, NOT_PERMITTED, "{what:?}");
        }
    }

    #[tokio::test]
    async fn an_agent_does_what_its_key_allows_while_it_lasts() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let (org, to) = (a.organization, a.member.membership);
        let hash = "decode(repeat('ab', 32), 'hex')";
        database
            .run(format!(
                "SET session_replication_role = replica; UPDATE keys SET hash = {hash} WHERE organization_id = '{org}'"
            ))
            .await;
        let now = OffsetDateTime::now_utc();
        let hash = [0xab; 32];
        assert_eq!(store.key_row([1; 32]).await.unwrap(), None);
        let agent = decide_key(store, hash, now).await.unwrap().unwrap();
        assert_eq!((agent.organization(), agent.role()), (org, Role::Admin));

        let given = change(store, org, &agent, to, Give(Role::Auditor)).await;
        assert_eq!(given, Ok(()));
        let owner = change(store, org, &agent, to, Give(Role::Owner)).await;
        assert_eq!(owner, ABOVE);
        assert!(
            log(&fixture)
                .await
                .starts_with("agent ops-agent role_given")
        );

        for (end, code) in [
            (
                "keys SET expires_at = now() - interval '1 second'",
                "key_expired",
            ),
            ("keys SET ended_at = now()", "key_ended"),
            ("agents SET ended_at = now()", "key_ended"),
        ] {
            database.run(format!("UPDATE {end}")).await;
            let now = OffsetDateTime::now_utc();
            let refused = decide_key(store, hash, now).await.unwrap().unwrap_err();
            assert_eq!(refused.code(), code);
            // Also for what it was let in to do a moment before.
            let refused = change(store, org, &agent, to, Take(Role::Auditor)).await;
            assert_eq!(refused, NOT_PERMITTED, "{end}");
            let repair = "SET session_replication_role = replica;
                UPDATE keys SET ended_at = NULL, expires_at = now() + interval '1 day';
                UPDATE agents SET ended_at = NULL";
            database.run(repair).await;
        }
        let taken = change(store, org, &agent, to, Take(Role::Auditor)).await;
        assert_eq!(taken, Ok(()));
    }

    /// Who was let in a moment before may change nothing once what let them in has ended.
    #[tokio::test]
    async fn whoever_acts_still_stands_there_when_the_change_is_made() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let (org, to, admin) = (a.organization, a.member.membership, &a.admin);
        let (person, now) = (admin.person, OffsetDateTime::now_utc());
        let totp = Proven::SecondStep(SecondStep::Totp);

        // Proving something more meanwhile is no end.
        let by = acting(&fixture, org, admin).await;
        let step_up = store.step_up(person, admin.session, totp, [1; 32], now);
        let session = step_up.await.unwrap().unwrap();
        let given = change(store, org, &by, to, Give(Role::Auditor)).await;
        assert_eq!(given, Ok(()));
        store.end_session(person, session, now).await.unwrap();
        let refused = change(store, org, &by, to, Take(Role::Auditor)).await;
        assert_eq!(refused, NOT_PERMITTED);

        for end in [
            "sessions SET expires_at = now() - interval '1 second'",
            "people SET disabled_at = now()",
        ] {
            let start = store.start_session(person, SignedInBy::Passkey, [2; 32], now);
            let session = start.await.unwrap().unwrap();
            let by = decide_inside(store, person, org, session, now).await;
            let by = by.unwrap().unwrap();
            // The trigger that ends the sessions of a disabled person is not what is tried here.
            database
                .run(format!(
                    "SET session_replication_role = replica; UPDATE {end}"
                ))
                .await;
            let refused = change(store, org, &by, to, Take(Role::Auditor)).await;
            assert_eq!(refused, NOT_PERMITTED, "{end}");
            database.run("DELETE FROM sessions").await;
        }
    }

    /// Whoever leaves the only organization they belong to is signed out by it, and it counts.
    #[tokio::test]
    async fn someone_leaves_by_themselves() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let by = decide_inside(store, a.admin.person, a.organization, a.admin.session, now);
        let by = by.await.unwrap().unwrap();
        let left = change(store, a.organization, &by, a.admin.membership, End).await;
        assert_eq!(left, Ok(()));
        let open = format!(
            "sessions WHERE revoked_at IS NULL AND id = '{}'",
            a.admin.session.as_uuid()
        );
        assert_eq!(count(&fixture, open).await, "0");
    }

    /// Two organizations part with someone at the same moment, and neither saw the other do it.
    #[tokio::test]
    async fn two_organizations_parting_with_someone_at_once_sign_them_out() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let now = OffsetDateTime::now_utc();
        let (by_a, by_b) = (
            Acting::operator(a.organization),
            Acting::operator(b.organization),
        );
        let first = store
            .begin(InOrganization::from(a.organization))
            .await
            .unwrap();
        let (first, ..) = first
            .end_membership(
                &TakingAway::untold(Role::Owner),
                &by_a,
                a.shared.membership,
                now,
            )
            .await
            .unwrap();
        let second = change(store, b.organization, &by_b, b.shared.membership, End);
        let commit = async {
            fixture.database.until_one_waits().await;
            first.commit().await.unwrap();
        };
        let (second, ()) = tokio::join!(second, commit);
        assert_eq!(second, Ok(()));
        let open = "sessions WHERE revoked_at IS NULL AND id = ";
        let session = fixture.shared_session.as_uuid();
        assert_eq!(count(&fixture, format!("{open}'{session}'")).await, "0");
    }

    #[tokio::test]
    async fn an_outside_login_from_before_leaving_does_not_count_after_coming_back() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        fixture
            .database
            .run(r#"UPDATE organizations SET rules = '{"methods":["outside_login"]}'"#)
            .await;
        let (person, now) = (fixture.shared, OffsetDateTime::now_utc());
        let theirs = |side: &crate::testing::Side| SignedInBy::OutsideLogin(side.outside);
        let start = store.start_session(person, theirs(a), [1; 32], now);
        let first = start.await.unwrap().unwrap();
        let more = Proven::SignIn(theirs(b));
        let step_up = store.step_up(person, first, more, [2; 32], now);
        let session = step_up.await.unwrap().unwrap();
        let enter = async |side: &crate::testing::Side| {
            let organization = side.organization;
            let decision = decide_inside(store, person, organization, session, now).await;
            decision.unwrap().map(|acting| acting.role())
        };
        assert_eq!(enter(a).await, Ok(Role::Member));

        let operator = Acting::operator(a.organization);
        let left = change(store, a.organization, &operator, a.shared.membership, End).await;
        assert_eq!(left, Ok(()));
        let proofs = format!(
            "session_proofs WHERE organization_id = '{}' AND person_id = '{}'",
            a.organization,
            person.as_uuid()
        );
        assert_eq!(count(&fixture, proofs).await, "0");
        let back = store.joining(a.organization, person, |mut tx| async move {
            let sql = "UPDATE memberships SET ended_at = NULL WHERE organization_id = $1 AND person_id = $2";
            let back = sqlx::query(sql)
                .bind(a.organization.as_uuid())
                .bind(person.as_uuid())
                .execute(tx.connection())
                .await?;
            Ok((tx, back.rows_affected()))
        });
        assert_eq!(back.await, Ok(1));
        let refused = enter(a).await.unwrap_err();
        assert_eq!(refused.reason, Missing::AnotherWay.into());
        // The session and what the other organization's login proved go on.
        assert_eq!(enter(b).await, Ok(Role::Member));
    }

    #[tokio::test]
    async fn a_disabled_owner_is_no_other_owner() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let org = a.organization;
        let operator = Acting::operator(org);
        let (one, two) = (a.admin.membership, a.member.membership);
        for owner in [one, two] {
            let made = change(store, org, &operator, owner, Give(Role::Owner)).await;
            assert_eq!(made, Ok(()));
        }
        let two_is = |disabled: &str| {
            let person = a.member.person.as_uuid();
            format!("UPDATE people SET disabled_at = {disabled} WHERE id = '{person}'")
        };
        database.run(two_is("now()")).await;
        for what in [Take(Role::Owner), End] {
            assert_eq!(change(store, org, &operator, one, what).await, LAST_OWNER);
        }
        database.run(two_is("NULL")).await;
        let taken = change(store, org, &operator, one, Take(Role::Owner)).await;
        assert_eq!(taken, Ok(()));
    }

    #[tokio::test]
    async fn an_organization_keeps_an_owner() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let org = a.organization;
        let (one, two) = (a.admin.membership, a.member.membership);
        let operator = Acting::operator(org);
        let made = change(store, org, &operator, one, Give(Role::Owner)).await;
        assert_eq!(made, Ok(()));
        let owner = acting(&fixture, org, &a.admin).await;
        for by in [&owner, &operator] {
            for what in [Take(Role::Owner), End] {
                assert_eq!(change(store, org, by, one, what).await, LAST_OWNER);
            }
        }

        // Two owners who remove each other at once: one of them stays.
        for what in [Take(Role::Owner), End] {
            let owners = [one, two];
            let given = change(store, org, &operator, two, Give(Role::Owner)).await;
            assert_eq!(given, Ok(()));
            let by = [
                acting(&fixture, org, &a.admin).await,
                acting(&fixture, org, &a.member).await,
            ];
            let (first, second) = tokio::join!(
                change(store, org, &by[0], owners[1], what),
                change(store, org, &by[1], owners[0], what)
            );
            let refused = match (first, second) {
                (Ok(()), Err(refused)) | (Err(refused), Ok(())) => refused,
                other => panic!("{other:?}"),
            };
            // The loser is no owner any more. As an admin they are too low, else they may nothing.
            assert!(matches!(refused, Error::NotAllowed(_)), "{refused:?}");
            let owners = held(&fixture).await.matches(":owner").count();
            assert_eq!(owners, 1);
            if matches!(what, Take(_)) {
                // Again from one owner, who is `one`.
                let _ = change(store, org, &operator, one, Give(Role::Owner)).await;
                let _ = change(store, org, &operator, two, Take(Role::Owner)).await;
            }
        }
    }

    async fn count(fixture: &Fixture, sql: String) -> String {
        fixture
            .database
            .value(format!("SELECT count(*) FROM {sql}"))
            .await
    }

    #[tokio::test]
    async fn ending_a_membership_ends_all_that_rests_on_it() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let org = a.organization;
        let now = OffsetDateTime::now_utc();
        let admin = acting(&fixture, org, &a.admin).await;
        for (member, cookie) in [(&a.member, [1; 32]), (&a.shared, [2; 32])] {
            fixture
                .database
                .run(format!(
                    "UPDATE sessions SET cookie_hash = decode(repeat('0{}', 32), 'hex') WHERE id = '{}'",
                    cookie[0],
                    member.session.as_uuid()
                ))
                .await;
            assert!(store.session(cookie, now).await.unwrap().is_some());
            let ended = change(store, org, &admin, member.membership, End).await;
            assert_eq!(ended, Ok(()));
            fixture.write_ends().await;

            let (id, app_session) = (member.membership, member.app_session);
            for left in [
                format!("memberships WHERE id = '{id}' AND ended_at IS NULL"),
                format!("app_sessions WHERE membership_id = '{id}' AND ended_at IS NULL"),
                format!("auth_codes WHERE app_session_id = '{app_session}' AND used_at IS NULL"),
                format!(
                    "refresh_tokens WHERE app_session_id = '{app_session}' AND revoked_at IS NULL"
                ),
                format!("membership_roles WHERE membership_id = '{id}'"),
                format!("group_members WHERE membership_id = '{id}'"),
                format!("access WHERE membership_id = '{id}'"),
            ] {
                assert_eq!(count(&fixture, left.clone()).await, "0", "{left}");
            }
        }

        // Whoever belongs nowhere now is signed out, and the other goes on in B alone.
        assert_eq!(store.session([1; 32], now).await.unwrap(), None);
        assert!(store.session([2; 32], now).await.unwrap().is_some());
        let (person, session) = (fixture.shared, fixture.shared_session);
        let to_a = decide_access(store, person, a.app, None, session, now).await;
        let Decision::Refused(refused) = to_a.unwrap() else {
            panic!("still let in");
        };
        assert_eq!(refused.reason, Reason::Ended);
        let to_b = decide_access(store, person, b.app, None, session, now).await;
        assert!(matches!(to_b.unwrap(), Decision::Granted(_)));

        // Nobody else lost anything: not the admin, nor the one who had ended before, nor B.
        for (left, there) in [
            ("sessions WHERE revoked_at IS NULL", "6"),
            ("app_sessions WHERE ended_at IS NULL", "4"),
            ("auth_codes WHERE used_at IS NULL", "4"),
            ("refresh_tokens WHERE revoked_at IS NULL", "4"),
            ("group_members", "2"),
            ("access", "4"),
        ] {
            assert_eq!(count(&fixture, left.to_owned()).await, there, "{left}");
        }
        let id = a.member.membership;
        let first = format!(
            r#"person admin membership_ended {{"roles": ["member"], "member": {{"id": "{id}", "name": "member"}}}}"#
        );
        assert_eq!(log(&fixture).await.lines().next(), Some(first.as_str()));

        // Someone who signs in again finds out why.
        let by = hallkeep_core::SignedInBy::Passkey;
        let start = store.start_session(a.member.person, by, [3; 32], now);
        let session = start.await.unwrap().unwrap();
        let again = decide_access(store, a.member.person, a.app, None, session, now).await;
        let Decision::Refused(refused) = again.unwrap() else {
            panic!("still let in");
        };
        assert_eq!(refused.reason, Reason::Ended);
    }
}
