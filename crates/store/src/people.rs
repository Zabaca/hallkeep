//! People as their organization knows them, which is by their memberships, and whoever is asking.

use std::collections::{BTreeSet, HashMap, HashSet};

use hallkeep_core::{
    Acting, Actor, AppId, ByName, Event, FIRST_LINK_LASTS, GroupId, Invitation, InvitationId,
    LINK_LASTS, Lacking, LeaveDate, MOST_LACKING_NAMED, Member, MemberChanged, MemberFilter,
    MemberKnown, MembershipId, Mention, Named, NewLink, OrganizationId, Page, Permission, PersonId,
    RecoveryUnderWay, Role, Sorted, Thing, Through, Whoami, Words, highest, plain_part,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::called::{Called, name_in, name_part_in};
use crate::error::{Error, Result, Taken};
use crate::invitations::To;
use crate::keys::made_by;
use crate::leave_dates::set_by;
use crate::manage::{each, mention, missing, rows_of, sorted};
use crate::oidc::HAS_SHOWN;
use crate::scope::{AsPerson, InOrganization, System, Tx};
use crate::sessions::hold;
use crate::signin::short_name;

/// Whether somebody is called by each of the words that were typed, as [`Looked`] has them. A name goes by its
/// key, as the lists do, and an address is in plain letters.
macro_rules! is_called {
    ($typed:literal, $plain:literal) => {
        concat!(
            "NOT EXISTS (
                SELECT FROM unnest(ARRAY(SELECT name_key(typed)
                    FROM unnest(",
            $typed,
            "::text[]) WITH ORDINALITY t (typed, n) ORDER BY n), ",
            $plain,
            "::text[]) words (word, plain)
                WHERE strpos(m.name_key || ' ' || m.address_key, word) = 0
                    AND strpos(m.address_key, lower(plain)) = 0)"
        )
    };
}
pub(crate) use is_called;

/// What somebody typed to find people, and the same as it stands in an address.
pub(crate) struct Looked<'a> {
    pub(crate) typed: Option<&'a [String]>,
    pub(crate) plain: Option<Vec<String>>,
}

impl<'a> Looked<'a> {
    pub(crate) fn for_words(words: Option<&'a Words>) -> Self {
        let typed = words.map(|words| words.0.as_slice());
        let plain = typed.map(|all| all.iter().map(|one| plain_part(one)).collect());
        Self { typed, plain }
    }
}

/// Whom a filter lets through. $1 is the organization.
macro_rules! members_like {
    () => {
        concat!(
            "($2::text IS NULL OR m.address_key = lower($2 COLLATE \"C\"))
        AND ($3::uuid IS NULL OR EXISTS (SELECT FROM group_members i
            WHERE i.organization_id = $1 AND i.group_id = $3 AND i.membership_id = m.id))
        AND ($4 OR m.ended_at IS NULL)
        AND ($7::text IS NULL OR m.name_here = name_here($1, $7))
        AND ",
            is_called!("$5", "$6")
        )
    };
}

/// $1 is the organization.
macro_rules! select_members {
    ($($rest:expr),*) => {
        concat!(
            "SELECT m.id, m.name_key, m.address_key, m.name::text, m.address::text, m.external_id, m.version, m.created_at,
                m.given_name::text, m.family_name::text,
                m.ended_at, CASE WHEN m.ended_at IS NOT NULL AND m.name_removed_at >= m.last_ended_at
                    THEN m.name_removed_at END AS name_removed_at,
                m.changed_at, m.changed_by_membership AS made_by_membership,
                l.leaves_at, l.leave_held, l.leave_is_theirs, l.leave_by_member, l.leave_by_agent,
                coalesce(
                    (SELECT w.name::text FROM memberships w
                        WHERE w.organization_id = m.organization_id AND w.id = l.leave_by_member),
                    (SELECT w.name::text FROM agents w
                        WHERE w.organization_id = m.organization_id AND w.id = l.leave_by_agent)
                ) AS leave_by_name,
                m.changed_by_agent AS made_by_agent,
                coalesce(
                    (SELECT w.name::text FROM memberships w
                        WHERE w.organization_id = m.organization_id AND w.id = m.changed_by_membership),
                    (SELECT w.name::text FROM agents w
                        WHERE w.organization_id = m.organization_id AND w.id = m.changed_by_agent)
                ) AS made_by_name, ARRAY(
                    SELECT r.key::text FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                ) AS roles,
                (SELECT coalesce(jsonb_agg(jsonb_build_array(g.id, g.name, g.title)
                        ORDER BY g.name), '[]')
                    FROM (SELECT * FROM group_members WHERE membership_id = m.id OFFSET 0) i
                    CROSS JOIN LATERAL (SELECT * FROM groups WHERE id = i.group_id OFFSET 0) g
                    WHERE i.organization_id = m.organization_id
                        AND g.organization_id = m.organization_id
                ) AS groups
            FROM memberships m
            LEFT JOIN LATERAL (
                SELECT d.leaves_at, d.held_at IS NOT NULL AS leave_held, d.is_theirs AS leave_is_theirs,
                    d.set_by_membership AS leave_by_member, d.set_by_agent AS leave_by_agent
                FROM leaving_dates d
                WHERE d.organization_id = m.organization_id AND d.membership_id = m.id
                    AND d.done_at IS NULL OFFSET 0) l ON true
            WHERE m.organization_id = $1 ",
            $($rest),*
        )
    };
}

fn leave_date(row: &PgRow) -> Result<Option<LeaveDate>> {
    let Some(at) = row.try_get("leaves_at")? else {
        return Ok(None);
    };
    let name: Option<Called> = row.try_get("leave_by_name")?;
    let name = name.map(|Called(name)| name);
    Ok(Some(LeaveDate {
        at,
        by: set_by(
            row.try_get("leave_by_member")?,
            row.try_get("leave_by_agent")?,
            name,
        ),
        is_held: row.try_get("leave_held")?,
        is_theirs: row.try_get("leave_is_theirs")?,
    }))
}

fn read(row: &PgRow) -> Result<Member> {
    let roles: Vec<String> = row.try_get("roles")?;
    let Json(groups): Json<Vec<(Uuid, String, Called)>> = row.try_get("groups")?;
    let group = |(id, name, Called(title))| Mention {
        id: GroupId::from_uuid(id),
        name,
        title,
    };
    Ok(Member {
        id: MembershipId::from_uuid(row.try_get("id")?),
        name: name_in(row, "name")?,
        given_name: name_part_in(row, "given_name")?,
        family_name: name_part_in(row, "family_name")?,
        address: row.try_get("address")?,
        external_id: row.try_get("external_id")?,
        version: row.try_get("version")?,
        roles: roles
            .iter()
            .map(|name| role(name))
            .collect::<Result<_, _>>()?,
        groups: groups.into_iter().map(group).collect(),
        created_at: row.try_get("created_at")?,
        ended_at: row.try_get("ended_at")?,
        leaving: leave_date(row)?,
        name_removed_at: row.try_get("name_removed_at")?,
        changed: match row.try_get("changed_at")? {
            Some(at) => Some(MemberChanged {
                at,
                by: made_by(row)?,
            }),
            None => None,
        },
    })
}

const ORGANIZATION: [&str; 3] = ["id", "name", "title"];

/// An organization that whoever runs the machine makes, and whom it is for.
#[derive(Clone, Debug)]
pub struct NewOrganization {
    pub title: String,
    /// The short name. Without one it is what is left of the title.
    pub name: Option<String>,
    /// Of its first owner.
    pub owner: String,
}

/// Somebody whom an address can belong to, as whoever runs the machine is shown them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub name: String,
    /// The short names of the organizations that they belong to.
    pub organizations: Vec<String>,
    /// What they are in each of those, in the same order.
    pub standings: Vec<Standing>,
    /// Those that show them with this address, which their admins can change at any time.
    pub shown_by: Vec<String>,
    /// They typed the address themselves, or accepted an invitation to it.
    pub gave_it: bool,
    /// When they said that it is not theirs after all.
    pub gave_it_up_at: Option<OffsetDateTime>,
}

/// What somebody is in an organization, as whoever runs the machine is shown it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// The names of their roles. None for a member who has no other.
    pub roles: Vec<String>,
    /// No other owner there is able to sign in: every other one is disabled, or there is none.
    pub is_only_owner: bool,
    /// They have left it.
    pub has_left: bool,
}

/// What came of saying that an address is somebody's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Vouched {
    /// It would be the first one's. Nothing was changed, because it was only asked. The other has shown that
    /// it is theirs, belongs to no organization now, and would lose it.
    Would(Holder, Option<Holder>),
    /// It counts as the first one's from now on, and no longer as the other's.
    Now(Holder, Option<Holder>),
    /// They have shown it before, or somebody vouched for it.
    Before(Holder),
    /// It was not said of whom, and these have it.
    Which(Vec<Holder>),
    /// Nobody has it who belongs to an organization, or not to the one that was named.
    Nobody,
    /// Only an organization shows it of these, who belong to others too. Its admins would decide what
    /// counts as theirs there.
    OnlyShown(Vec<Holder>),
    /// Somebody has shown that it is theirs who belongs to no organization and is disabled. They keep it, as
    /// they do when somebody new is invited to it.
    Disabled(Holder),
    /// Somebody else has shown at the same moment that it is theirs.
    Another,
}

/// Somebody who has an address, with their places.
struct Candidate {
    person: PersonId,
    is_verified: bool,
    is_disabled: bool,
    gave_it: bool,
    gave_it_up_at: Option<OffsetDateTime>,
    places: Vec<HeldPlace>,
}

struct HeldPlace {
    organization: Mention<OrganizationId>,
    member: Named<MembershipId>,
    /// Whether the organization shows the person with this address.
    shows_it: bool,
    /// Whether they said there that the address which it shows is theirs.
    is_said: bool,
    standing: Standing,
}

impl Candidate {
    fn shown(&self) -> Holder {
        let names = self.places.iter();
        let shown_by = self.places.iter().filter(|place| place.shows_it);
        Holder {
            name: self
                .places
                .first()
                .map(|place| place.member.name.clone())
                .unwrap_or_default(),
            organizations: names.map(|place| place.organization.name.clone()).collect(),
            standings: self
                .places
                .iter()
                .map(|place| place.standing.clone())
                .collect(),
            shown_by: shown_by
                .map(|place| place.organization.name.clone())
                .collect(),
            gave_it: self.gave_it,
            gave_it_up_at: self.gave_it_up_at,
        }
    }

    fn belongs(&self) -> bool {
        self.places.iter().any(|place| !place.standing.has_left)
    }

    /// Whether the operator's word is enough. An address that only an organization shows is what its admins
    /// say, and a verified one counts everywhere: so no other organization may be opened by it. One that
    /// they gave up came from them once, and the operator is told to ask them.
    fn can_be_vouched_for(&self) -> bool {
        self.is_verified || self.gave_it || self.gave_it_up_at.is_some() || self.places.len() == 1
    }
}

/// What is done at the machine itself.
impl Store {
    /// Makes an organization with the invitation of its first owner. Whether somebody signs in with that
    /// address already is not looked at, so nothing says it.
    pub async fn create_organization(
        &self,
        by: &Acting,
        new: &NewOrganization,
        link: &NewLink,
        now: OffsetDateTime,
    ) -> Result<(Mention<OrganizationId>, Invitation)> {
        if by.through() != Through::Machine {
            return Err(hallkeep_core::NotAllowed::Permission.into());
        }
        self.system(System::Operator, |mut tx| async move {
            let organization = Mention {
                id: by.organization(),
                name: new.name.clone().unwrap_or_else(|| short_name(&new.title)),
                title: new.title.clone(),
            };
            sqlx::query("INSERT INTO organizations (id, name, title) VALUES ($1, $2, $3)")
                .bind(organization.id.as_uuid())
                .bind(&organization.name)
                .bind(&organization.title)
                .execute(tx.connection())
                .await?;
            let mut tx = tx.in_organization(organization.id).await?;
            tx.create_roles().await?;
            let event = Event::OrganizationMade {
                organization: organization.clone(),
                for_app: None,
                had_app: false,
                their_id: None,
                had_by: None,
            };
            tx.record(by.actor(), &event).await?;
            let to = To {
                address: &new.owner,
                name: None,
                role: Role::Owner,
                groups: &[],
                with_app: None,
                by_app: None,
            };
            let id = InvitationId::new();
            let mut tx = tx
                .make_invitation(
                    id,
                    (by.actor(), by.through()),
                    &to,
                    link,
                    self.letters_a_day,
                    now,
                )
                .await?;
            let invitation = tx.invitation(id, now).await?;
            Ok((tx, (organization, invitation)))
        })
        .await
    }

    /// Takes the word of whoever runs the machine that an address belongs to the person who has given it
    /// as theirs, or of whom the only organization that they belong to shows it. It counts in every
    /// organization of theirs, so no admin can do it. `organization` is the
    /// short name of one that they belong to, for when several people gave the same. Without `is_sure` it
    /// only says whose it would be: anybody can be invited with any address and accept that themselves.
    pub async fn vouch(
        &self,
        address: &str,
        organization: Option<&str>,
        is_sure: bool,
        now: OffsetDateTime,
    ) -> Result<Vouched> {
        let vouched = self.system(System::Operator, |mut tx| async move {
            let mut all = tx.who_gave(address).await?;
            if let Some(name) = organization {
                all.retain(|one| one.places.iter().any(|at| at.organization.name == name));
            }
            let (mut all, only_shown): (Vec<_>, Vec<_>) =
                all.into_iter().partition(Candidate::can_be_vouched_for);
            // Whoever gave it up is not in the way of somebody who did not.
            if all.iter().any(|one| one.gave_it_up_at.is_none()) {
                all.retain(|one| one.gave_it_up_at.is_none());
            }
            let one = match all.as_slice() {
                [] if !only_shown.is_empty() => {
                    let shown = only_shown.iter().map(Candidate::shown).collect();
                    return Ok((tx, Vouched::OnlyShown(shown)));
                }
                [] => return Ok((tx, Vouched::Nobody)),
                [one] => one,
                several => {
                    let several = several.iter().map(Candidate::shown).collect();
                    return Ok((tx, Vouched::Which(several)));
                }
            };
            if one.is_verified {
                return Ok((tx, Vouched::Before(one.shown())));
            }
            // If anybody, somebody who belongs nowhere: of the others, whoever has shown it is the one.
            let from = tx.who_has_shown(address).await?;
            if let Some(from) = from.as_ref().filter(|from| from.is_disabled) {
                return Ok((tx, Vouched::Disabled(from.shown())));
            }
            if !is_sure {
                let from = from.as_ref().map(Candidate::shown);
                return Ok((tx, Vouched::Would(one.shown(), from)));
            }
            // They may be joining another organization at this moment. Nobody does from here on.
            let both = from.iter().map(|from| from.person).chain([one.person]);
            for person in both.collect::<BTreeSet<_>>() {
                let mut own = tx.as_person(person).await?;
                hold(person).fetch_optional(own.connection()).await?;
                tx = own.enter(System::Operator).await?;
            }
            let gave_it_up_at = one.gave_it_up_at;
            let now_there = tx.places_with(address, false).await?;
            let now_there = now_there.into_iter().find(|now| now.person == one.person);
            let one = match &now_there {
                Some(now) if now.can_be_vouched_for() => now,
                Some(now) => return Ok((tx, Vouched::OnlyShown(vec![now.shown()]))),
                None => return Ok((tx, Vouched::Nobody)),
            };
            if one.gave_it_up_at != gave_it_up_at {
                let from = from.as_ref().map(Candidate::shown);
                return Ok((tx, Vouched::Would(one.shown(), from)));
            }
            let from_now = tx.who_has_shown(address).await?;
            let is_same = from_now.as_ref().map(|now| now.person) == from.map(|from| from.person);
            if !is_same || from_now.iter().any(Candidate::belongs) {
                return Ok((tx, Vouched::Another));
            }
            if let Some(from) = from_now.as_ref().filter(|from| from.is_disabled) {
                return Ok((tx, Vouched::Disabled(from.shown())));
            }
            if let Some(from) = &from_now {
                let own = tx.as_person(from.person).await?;
                let own = own.take_back(address, None, now).await?;
                tx = own.enter(System::Operator).await?;
                let event = |member| Event::AddressTakenBack { member };
                tx = tx.record_of(from, event).await?;
            }
            let mut own = tx.as_person(one.person).await?;
            // They told the operator that it is theirs after all.
            own.has_address(address, one.gave_it_up_at.is_some())
                .await?;
            let mut tx = own.enter(System::Operator).await?;
            sqlx::query(
                "UPDATE person_emails SET verified_at = $3 WHERE verified_at IS NULL AND id = (
                    SELECT id FROM person_emails WHERE person_id = $1
                        AND address_key = lower($2 COLLATE \"C\")
                    ORDER BY id LIMIT 1)",
            )
            .bind(one.person.as_uuid())
            .bind(address)
            .bind(now)
            .execute(tx.connection())
            .await?;
            let event = |member| Event::AddressVouched { member };
            let tx = tx.record_of(one, event).await?;
            let from = from_now.as_ref().map(Candidate::shown);
            Ok((tx, Vouched::Now(one.shown(), from)))
        });
        match vouched.await {
            Err(Error::Taken(Taken::Address)) => Ok(Vouched::Another),
            vouched => vouched,
        }
    }

    /// Takes back that an address counts as somebody's, whether it was vouched for or a letter showed it,
    /// and says whose it was. Also from someone who has left, who would keep it from whoever it belongs to.
    pub async fn take_back_address(
        &self,
        address: &str,
        now: OffsetDateTime,
    ) -> Result<Option<Holder>> {
        self.system(System::Operator, |mut tx| async move {
            let Some(one) = tx.who_has_shown(address).await? else {
                return Ok((tx, None));
            };
            let mut own = tx.as_person(one.person).await?;
            hold(one.person).fetch_optional(own.connection()).await?;
            let own = own.take_back(address, None, now).await?;
            let tx = own.enter(System::Operator).await?;
            let event = |member| Event::AddressTakenBack { member };
            let tx = tx.record_of(&one, event).await?;
            Ok((tx, Some(one.shown())))
        })
        .await
    }
}

impl Tx<System> {
    /// Writes it down in every organization that they belong to, or else in those that they have left, but only
    /// where the address is shown and they said that it is theirs. Any other would learn that they have one that
    /// it does not know of, or that one is theirs which an admin there wrote. Somewhere it has to be: where there
    /// is no such place, only whoever runs the machine reads it.
    async fn record_of(
        self,
        one: &Candidate,
        event: impl Fn(Named<MembershipId>) -> Event,
    ) -> Result<Self> {
        let mut tx = self;
        let belongs = one.belongs();
        let is_to_know = |place: &&HeldPlace| {
            place.shows_it && place.is_said && !(belongs && place.standing.has_left)
        };
        if !one.places.iter().any(|place| is_to_know(&place)) {
            if let Some(place) = one.places.first() {
                tx.record(Actor::Operator, &event(place.member.clone()))
                    .await?;
            }
            return Ok(tx);
        }
        for place in one.places.iter().filter(is_to_know) {
            let mut inside = tx.in_organization(place.organization.id).await?;
            let event = event(place.member.clone());
            inside.record(Actor::Operator, &event).await?;
            tx = inside.enter(System::Operator).await?;
        }
        Ok(tx)
    }

    /// Everybody who has given this address as theirs or is shown with it, and belongs to an organization
    /// now.
    async fn who_gave(&mut self, address: &str) -> Result<Vec<Candidate>> {
        let mut all = self.places_with(address, false).await?;
        // Whoever has shown that it is theirs is the one, whoever else typed it.
        if let Some(at) = all.iter().position(|one| one.is_verified) {
            return Ok(vec![all.swap_remove(at)]);
        }
        Ok(all)
    }

    /// Whoever has shown that it is theirs, also when they have left.
    async fn who_has_shown(&mut self, address: &str) -> Result<Option<Candidate>> {
        let all = self.places_with(address, true).await?;
        Ok(all.into_iter().find(|one| one.is_verified))
    }

    /// The same with every place of theirs, and with those that they have left if that is asked for.
    async fn places_with(&mut self, address: &str, with_left: bool) -> Result<Vec<Candidate>> {
        let rows = sqlx::query(
            "SELECT m.person_id, m.id AS member_id, m.name::text AS member_name,
                o.id, o.name::text, o.title::text,
                m.address_key = lower($1 COLLATE \"C\") AS shows_it,
                m.address_said, m.ended_at IS NOT NULL AS has_left,
                ARRAY(SELECT r.key::text FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                    ORDER BY r.key) AS roles,
                EXISTS (SELECT FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    JOIN memberships other ON other.organization_id = h.organization_id
                        AND other.id = h.membership_id
                    JOIN people p ON p.id = other.person_id
                    WHERE h.organization_id = m.organization_id AND h.membership_id <> m.id
                        AND r.key = 'owner' AND other.ended_at IS NULL
                        AND p.disabled_at IS NULL) AS has_other_owner,
                EXISTS (SELECT FROM person_emails g WHERE g.person_id = m.person_id
                    AND g.address_key = lower($1 COLLATE \"C\") AND g.given) AS gave_it,
                EXISTS (SELECT FROM person_emails v WHERE v.person_id = m.person_id
                    AND v.address_key = lower($1 COLLATE \"C\")
                    AND v.verified_at IS NOT NULL) AS is_verified,
                (SELECT max(u.given_up_at) FROM person_emails u WHERE u.person_id = m.person_id
                    AND u.address_key = lower($1 COLLATE \"C\")) AS gave_it_up_at,
                EXISTS (SELECT FROM people p WHERE p.id = m.person_id
                    AND p.disabled_at IS NOT NULL) AS is_disabled
            FROM memberships m JOIN organizations o ON o.id = m.organization_id
            WHERE (m.ended_at IS NULL OR $2) AND m.person_id IN (
                SELECT person_id FROM person_emails
                WHERE address_key = lower($1 COLLATE \"C\")
                UNION SELECT person_id FROM memberships
                WHERE address_key = lower($1 COLLATE \"C\") AND ended_at IS NULL)
            ORDER BY m.person_id, o.name",
        )
        .bind(address)
        .bind(with_left)
        .fetch_all(self.connection())
        .await?;
        let mut all: Vec<Candidate> = Vec::new();
        for row in &rows {
            let person = PersonId::from_uuid(row.try_get("person_id")?);
            let roles: Vec<String> = row.try_get("roles")?;
            let is_owner = roles.iter().any(|role| role == Role::Owner.as_str());
            let standing = Standing {
                is_only_owner: is_owner && !row.try_get::<bool, _>("has_other_owner")?,
                has_left: row.try_get("has_left")?,
                roles,
            };
            let place = HeldPlace {
                organization: mention(row, ORGANIZATION, OrganizationId::from_uuid)?,
                member: Named {
                    id: MembershipId::from_uuid(row.try_get("member_id")?),
                    name: name_in(row, "member_name")?,
                },
                shows_it: row.try_get("shows_it")?,
                is_said: row.try_get("address_said")?,
                standing,
            };
            match all.last_mut().filter(|one| one.person == person) {
                Some(one) => one.places.push(place),
                None => all.push(Candidate {
                    person,
                    is_verified: row.try_get("is_verified")?,
                    is_disabled: row.try_get("is_disabled")?,
                    gave_it: row.try_get("gave_it")?,
                    gave_it_up_at: row.try_get("gave_it_up_at")?,
                    places: vec![place],
                }),
            }
        }
        Ok(all)
    }
}

impl Tx<InOrganization> {
    /// `among` leaves in only these, whom the caller has looked up.
    pub(crate) async fn people(
        &mut self,
        filter: &MemberFilter,
        page: &Page<ByName>,
        among: Option<&[Uuid]>,
    ) -> Result<Sorted<Member>> {
        let looked = Looked::for_words(filter.search.as_ref());
        let group = filter.group.map(GroupId::as_uuid);
        // Few have a role: they are looked up first, so that the whole list is not walked for them.
        let with_role = match filter.role {
            Some(role) => Some(self.holders(role, among).await?),
            None => None,
        };
        let among = with_role.as_deref().or(among);
        // Planned anew for each question: what is asked for differs, and a connection keeps one plan for all,
        // which reads everybody to find one address.
        let total = sqlx::query_scalar(concat!(
            "SELECT count(*) FROM memberships m WHERE m.organization_id = $1 AND ",
            members_like!(),
            " AND ($8::uuid[] IS NULL OR m.id = ANY ($8))"
        ))
        .bind(self.organization())
        .bind(&filter.address)
        .bind(group)
        .bind(filter.ended)
        .bind(looked.typed)
        .bind(&looked.plain)
        .bind(&filter.called)
        .bind(among)
        .persistent(false)
        .fetch_one(self.connection())
        .await?;
        // For each person on the page a few rows are looked up.
        self.only_by_index().await?;
        let after = page.after.as_ref();
        let rows = sqlx::query(select_members!(
            "AND ",
            members_like!(),
            " AND ($8::text IS NULL OR (m.name_key, m.address_key, m.id) > ($8, $9, $10))
            AND ($12::uuid[] IS NULL OR m.id = ANY ($12))
            ORDER BY m.name_key, m.address_key, m.id LIMIT $11"
        ))
        .bind(self.organization())
        .bind(&filter.address)
        .bind(group)
        .bind(filter.ended)
        .bind(looked.typed)
        .bind(&looked.plain)
        .bind(&filter.called)
        .bind(after.map(|after| &after.name))
        .bind(after.map(|after| &after.address))
        .bind(after.map(|after| after.id))
        .bind(rows_of(page))
        .bind(among)
        .persistent(false)
        .fetch_all(self.connection())
        .await?;
        sorted(rows, page.limit, total, read)
    }

    /// The memberships that have this role, of those in `among` where it is said.
    async fn holders(&mut self, role: Role, among: Option<&[Uuid]>) -> Result<Vec<Uuid>> {
        Ok(sqlx::query_scalar(
            "SELECT h.membership_id FROM membership_roles h
            JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
            WHERE h.organization_id = $1 AND r.key = $2
                AND ($3::uuid[] IS NULL OR h.membership_id = ANY ($3))",
        )
        .bind(self.organization())
        .bind(role.as_str())
        .bind(among)
        .fetch_all(self.connection())
        .await?)
    }

    /// Of somebody who has left there is nothing to do any more.
    pub(crate) async fn person_known(
        &mut self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> Result<MemberKnown> {
        let is_here: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM memberships
                WHERE organization_id = $1 AND id = $2 AND ended_at IS NULL)",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if !is_here || !by.may(Permission::StartRecovery) {
            return Ok(MemberKnown::default());
        }
        let recovery = self.recovery_under_way(id, now, LINK_LASTS).await?;
        Ok(MemberKnown { recovery })
    }

    /// The last that was started here within this time, unless it was stopped, and with the first letter to
    /// somebody whom a move brought in as much more. It is told from the log, which says nothing of what came of
    /// it.
    pub(crate) async fn recovery_under_way(
        &mut self,
        id: MembershipId,
        now: OffsetDateTime,
        within: Duration,
    ) -> Result<Option<RecoveryUnderWay>> {
        let is_first: Option<bool> = sqlx::query_scalar(
            "SELECT may_come_by_letter(person_id) FROM memberships
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let lasts = if is_first == Some(true) {
            FIRST_LINK_LASTS
        } else {
            LINK_LASTS
        };
        let after = now - within - (lasts - LINK_LASTS);
        let row = sqlx::query(
            "SELECT l.at, l.kind, CASE l.actor WHEN 'person' THEN l.actor_id END AS made_by_membership,
                CASE l.actor WHEN 'agent' THEN l.actor_id END AS made_by_agent,
                l.actor_name AS made_by_name
            FROM audit_log l
            WHERE l.organization_id = $1 AND l.kind IN ('recovery_started', 'recovery_stopped')
                AND l.at > $3 AND l.details #>> '{member,id}' = $2::uuid::text
            ORDER BY l.at DESC, l.id DESC LIMIT 1",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(after)
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        if row.try_get::<&str, _>("kind")? != "recovery_started" {
            return Ok(None);
        }
        let started_at: OffsetDateTime = row.try_get("at")?;
        Ok(Some(RecoveryUnderWay {
            started_at,
            by: made_by(&row)?,
            until: started_at + lasts,
        }))
    }

    /// Those here who were given access to the app, and lack a first or a last name that it needs. Nobody of
    /// another organization is among them or counted.
    pub(crate) async fn lacking_names(&mut self, app: AppId) -> Result<Option<Lacking>> {
        // Who was given access and who lacks a name are put together here and not by Postgres, which before
        // it has counted an organization would go through the ones again for each of the others.
        let given: Vec<Uuid> = sqlx::query_scalar(
            "SELECT a.membership_id FROM access a
                JOIN apps p ON p.id = a.app_id AND p.needs_full_name
                WHERE a.organization_id = $1 AND a.app_id = $2 AND a.membership_id IS NOT NULL
            UNION ALL
            SELECT i.membership_id FROM access a
                JOIN apps p ON p.id = a.app_id AND p.needs_full_name
                JOIN group_members i ON i.organization_id = a.organization_id AND i.group_id = a.group_id
                WHERE a.organization_id = $1 AND a.app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        if given.is_empty() {
            return Ok(None);
        }
        let given: HashSet<Uuid> = given.into_iter().collect();
        let mut rows = sqlx::query(
            "SELECT m.id, m.name::text FROM memberships m
            WHERE m.organization_id = $1 AND m.ended_at IS NULL
                AND (m.given_name IS NULL OR m.family_name IS NULL)
            ORDER BY m.name_key, m.address_key, m.id",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        let mut kept = Vec::with_capacity(rows.len());
        for row in rows.drain(..) {
            if given.contains(&row.try_get("id")?) {
                kept.push(row);
            }
        }
        if kept.is_empty() {
            return Ok(None);
        }
        let named = |row: &PgRow| {
            Ok(Named {
                id: MembershipId::from_uuid(row.try_get("id")?),
                name: name_in(row, "name")?,
            })
        };
        Ok(Some(Lacking {
            total: u64::try_from(kept.len()).unwrap_or(u64::MAX),
            first: kept
                .iter()
                .take(MOST_LACKING_NAMED)
                .map(named)
                .collect::<Result<_>>()?,
        }))
    }

    /// Also someone whose membership has ended.
    pub(crate) async fn person_here(&mut self, id: MembershipId) -> Result<Member> {
        let row = sqlx::query(select_members!("AND m.id = $2"))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        read(&row.ok_or(missing(Thing::Person))?)
    }

    /// The highest role that any of these people has, or had when they left.
    pub(crate) async fn highest_of(&mut self, people: &[MembershipId]) -> Result<Role> {
        let roles = self.highest_of_each(people).await?;
        Ok(roles.into_values().max().unwrap_or(Role::Member))
    }

    /// The same for each of them. An ended membership holds no role, and what the person has in an app is as much as it
    /// was, so the log says what they were. An owner's is only asked for by an owner, so where the log does not go back
    /// that far, they count as one.
    pub(crate) async fn highest_of_each(
        &mut self,
        people: &[MembershipId],
    ) -> Result<HashMap<MembershipId, Role>> {
        let rows: Vec<(Uuid, Option<Vec<String>>)> = sqlx::query_as(
            "SELECT m.id, CASE WHEN m.ended_at IS NULL THEN ARRAY(
                    SELECT r.key::text FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = $1 AND h.membership_id = m.id)
                ELSE (SELECT ARRAY(SELECT jsonb_array_elements_text(l.details -> 'roles'))
                    FROM audit_log_about a JOIN audit_log l ON l.id = a.entry_id
                    WHERE a.organization_id = $1 AND a.about = m.id AND l.kind = 'membership_ended'
                        AND l.details -> 'member' ->> 'id' = m.id::text
                    ORDER BY a.at DESC, a.entry_id DESC LIMIT 1) END
            FROM memberships m WHERE m.organization_id = $1 AND m.id = ANY ($2)",
        )
        .bind(self.organization())
        .bind(each(people, |id| id.as_uuid()))
        .fetch_all(self.connection())
        .await?;
        let of = |(id, roles): (Uuid, Option<Vec<String>>)| {
            let id = MembershipId::from_uuid(id);
            let Some(roles) = roles else {
                return Ok((id, Role::Owner));
            };
            let roles = roles.iter().map(|name| role(name));
            let roles = roles.collect::<Result<_, _>>()?;
            Ok((id, highest(&roles)))
        };
        rows.into_iter().map(of).collect()
    }

    /// Someone whose membership has not ended. It reads their name and no more: a large change asks for each
    /// of hundreds, and all that is shown of somebody takes several times as long to ask for.
    pub(crate) async fn person_now(&mut self, id: MembershipId) -> Result<Named<MembershipId>> {
        let row = sqlx::query(
            "SELECT name::text FROM memberships WHERE organization_id = $1 AND id = $2 AND ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(Named {
            id,
            name: name_in(&row.ok_or(missing(Thing::Person))?, "name")?,
        })
    }

    /// That there is such a person here, also one whose membership has ended.
    pub(crate) async fn is_known(&mut self, id: MembershipId) -> Result<()> {
        let row = sqlx::query("SELECT FROM memberships WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        row.map(drop).ok_or(missing(Thing::Person))
    }

    pub(crate) async fn whoami(&mut self, actor: Actor) -> Result<Whoami> {
        let organization =
            sqlx::query("SELECT id, name::text, title::text FROM organizations WHERE id = $1")
                .bind(self.organization())
                .fetch_one(self.connection())
                .await?;
        let organization = mention(&organization, ORGANIZATION, OrganizationId::from_uuid)?;
        let (name, address_is_verified) = match actor {
            Actor::Person(id) => {
                let me: (Called, Uuid, String, bool) = sqlx::query_as(
                    "SELECT name::text, person_id, address::text, address_said FROM memberships
                    WHERE organization_id = $1 AND id = $2",
                )
                .bind(self.organization())
                .bind(id.as_uuid())
                .fetch_one(self.connection())
                .await?;
                // An outside login that their organization runs can have signed them in, so it is told no
                // more than an app is.
                let (Called(name), person, address, is_said) = me;
                let has_shown = sqlx::query_scalar(HAS_SHOWN).bind(person).bind(address);
                let has_shown = self.ask_as(PersonId::from_uuid(person), has_shown).await?;
                (name, Some(has_shown && is_said))
            }
            Actor::Agent(id) => {
                let name = sqlx::query_scalar(
                    "SELECT name::text FROM agents WHERE organization_id = $1 AND id = $2",
                )
                .bind(self.organization())
                .bind(id.as_uuid())
                .fetch_one(self.connection())
                .await?;
                (name, None)
            }
            Actor::Operator | Actor::System => ("Hallkeep".to_owned(), None),
        };
        Ok(Whoami {
            organization,
            name,
            address_is_verified,
            apps: None,
        })
    }
}

impl Tx<AsPerson> {
    /// Those the person belongs to now.
    pub(crate) async fn organizations(&mut self) -> Result<Vec<Mention<OrganizationId>>> {
        let rows = sqlx::query(
            "SELECT o.id, o.name::text, o.title::text FROM organizations o
            JOIN memberships m ON m.organization_id = o.id
            WHERE m.person_id = $1 AND m.ended_at IS NULL ORDER BY o.name",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        rows.iter()
            .map(|row| mention(row, ORGANIZATION, OrganizationId::from_uuid))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        InvitationFilter, InvitationKind, Invitations, Management, Words, looks_like,
    };

    use super::*;
    use crate::testing::Fixture;

    fn page(after: Option<ByName>, limit: u16) -> Page<ByName> {
        Page { after, limit }
    }

    /// In one way on every server, whatever language it was set up in.
    #[tokio::test]
    async fn names_are_sorted_without_regard_to_capitals_or_marks() {
        let fixture = Fixture::create().await;
        for (name, key) in [
            ("Robin Vega", "robin vega"),
            ("ÉVA", "eva"),
            // Written with the mark beside the letter.
            ("E\u{301}va", "eva"),
            ("İnci Işık", "inci isik"),
            ("Łukasz Ørsted", "lukasz orsted"),
            ("Ægir Œuvre", "aegir oeuvre"),
            ("Straße", "strasse"),
            ("Ｋｉｍ", "kim"),
            ("ひらがな", "ひらか\u{3099}な"),
            ("O'Neil", "o'neil"),
        ] {
            let sql = format!("SELECT name_key('{}')", name.replace('\'', "''"));
            assert_eq!(fixture.database.value(sql).await, key, "{name}");
        }
    }

    /// Every letter that `core` knows to be drawn like a plain one is that one here too.
    #[tokio::test]
    async fn a_name_is_read_with_the_plain_letters_that_its_own_look_like() {
        let fixture = Fixture::create().await;
        // As small letters two of them are drawn like others, and the third is written for an s.
        let others = ['\u{39d}', '\u{3a5}', '\u{17f}'];
        let alike = (char::MIN..=char::MAX)
            .filter(|letter| !letter.is_ascii() && !others.contains(letter))
            .filter_map(|letter| Some((letter, looks_like(letter)?)));
        let (letters, plain): (Vec<_>, Vec<_>) = alike
            .map(|(letter, plain)| (letter.to_string(), plain.to_string()))
            .unzip();
        assert!(letters.len() > 150, "{}", letters.len());
        let as_read = "SELECT letter FROM unnest($1::text[], $2::text[]) AS a (letter, plain)
            WHERE hallkeep.as_read(letter) <> hallkeep.as_read(plain)";
        let not: Vec<String> = sqlx::query_scalar(as_read)
            .bind(letters)
            .bind(plain)
            .fetch_all(fixture.database.pool())
            .await
            .unwrap();
        assert_eq!(not, Vec::<String>::new());
    }

    /// What `core` leaves out of a name because nobody sees it is not in the way here, and every space is one.
    #[tokio::test]
    async fn a_name_is_read_without_what_nobody_sees() {
        let fixture = Fixture::create().await;
        let read = |name: String| format!("a{name}b");
        let unseen = ('\u{1}'..=char::MAX)
            .filter(|one| hallkeep_core::is_unseen(*one) || one.is_control())
            .chain([
                '\u{e000}',
                '\u{f8ff}',
                '\u{fff9}',
                '\u{f0000}',
                '\u{10ffff}',
            ]);
        let (names, shown): (Vec<_>, Vec<_>) = unseen
            .map(|one| {
                // A joiner can do something between two letters, and does nothing between these.
                let name = read(one.to_string());
                let shown = hallkeep_core::title_shown(&name);
                (name, shown)
            })
            .unzip();
        assert!(names.len() > 4000, "{}", names.len());
        let sql = "SELECT name FROM unnest($1::text[], $2::text[]) AS a (name, shown)
            WHERE hallkeep.as_read(name) <> shown";
        let not: Vec<String> = sqlx::query_scalar(sql)
            .bind(names)
            .bind(shown)
            .fetch_all(fixture.database.pool())
            .await
            .unwrap();
        assert_eq!(not, Vec::<String>::new());
    }

    /// There is one way to compare two names, and it is the stricter one: marks, capitals, letters of another
    /// alphabet and what nobody sees make no other name of it, wherever it is asked.
    #[tokio::test]
    async fn two_names_that_read_the_same_are_the_same_everywhere() {
        let fixture = Fixture::create().await;
        let (a, store) = (&fixture.a, &fixture.store);
        let by = Acting::operator(a.organization);
        for name in [
            "Eva Lind",
            "ÉVA  LIND",
            "Еva Lind",
            "E\u{200b}va\u{a0}Lind",
            "Ｅｖａ Lind",
        ] {
            let sql = format!(
                "UPDATE memberships SET name = '{name}' WHERE id = '{}'",
                a.member.membership
            );
            fixture.database.run(sql).await;
            let filter = MemberFilter {
                called: Some("Eva Lind".to_owned()),
                ..MemberFilter::default()
            };
            let found = store.people(&by, &filter, &page(None, 10)).await.unwrap();
            assert_eq!(found.items.len(), 1, "{name:?}");
        }
    }

    /// A page reads the groups of whoever is on it and no others, and an address that is looked for is found
    /// by itself, also when the same connection was asked for all kinds of things before.
    #[tokio::test]
    async fn a_page_of_people_reads_the_groups_of_those_on_it() {
        const TIMES: usize = 8;
        for counts in [None, Some((0, 0, 2)), Some((0, 500, 200)), Some((3, 1, 1))] {
            let mut fixture = Fixture::create().await;
            let own = fixture.a.organization;
            // Everybody is in 3 of 200 groups.
            let fill = format!(
                "INSERT INTO people (id, name)
                    SELECT gen_random_uuid(), 'Many ' || n FROM generate_series(1, 3000) n;
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                    SELECT gen_random_uuid(), '{own}', id, name,
                        replace(lower(name), ' ', '-') || '@example.com'
                    FROM people WHERE name LIKE 'Many %';
                INSERT INTO groups (id, organization_id, name, title)
                    SELECT gen_random_uuid(), '{own}', 'many-' || n, 'Many ' || n
                    FROM generate_series(1, 200) n;
                INSERT INTO group_members (organization_id, group_id, membership_id)
                    SELECT '{own}', g.id, m.id
                    FROM (SELECT id, row_number() OVER () AS n FROM memberships
                        WHERE organization_id = '{own}' AND name LIKE 'Many %') m
                    JOIN (SELECT id, row_number() OVER () AS n FROM groups
                        WHERE organization_id = '{own}' AND name LIKE 'many-%') g
                    ON g.n IN (m.n % 200 + 1, (m.n + 7) % 200 + 1, (m.n + 99) % 200 + 1)"
            );
            fixture.database.run(fill).await;
            match counts {
                Some((rows, pages, of_indexes)) => {
                    fixture.count_as(rows, pages, of_indexes).await;
                }
                None => fixture.database.run("ANALYZE").await,
            }
            let by = Acting::operator(own);
            let many = MemberFilter {
                search: Some(Words(vec!["many".to_owned()])),
                ..MemberFilter::default()
            };
            // Harder than anything Postgres expects of one that it does not know, so it takes that for the better
            // plan and keeps it.
            let hard = MemberFilter {
                search: Some(Words(vec!["many".to_owned(); 20])),
                group: Some({
                    let id = "SELECT id FROM groups WHERE name = 'many-7'";
                    GroupId::from_uuid(fixture.database.value(id).await.parse().unwrap())
                }),
                ..MemberFilter::default()
            };
            let one = MemberFilter {
                address: Some("many-2999@example.com".to_owned()),
                ..MemberFilter::default()
            };
            // Counting ends the connections, so what is asked after something else is asked in the same turn.
            let mut read = Vec::new();
            for then in [&[][..], &[(&hard, 45)], &[(&hard, 45), (&one, 1)]] {
                let of_groups = fixture.all_read_of("group%").await;
                let everybody = fixture.all_read_of("memberships").await;
                for _ in 0..TIMES {
                    let found = fixture.store.people(&by, &many, &page(None, 10)).await;
                    let found = found.unwrap();
                    assert_eq!((found.items.len(), found.total), (10, 3000));
                    assert!(found.items.iter().all(|one| one.groups.len() == 3));
                }
                for (asked, total) in then {
                    for _ in 0..TIMES {
                        let found = fixture.store.people(&by, asked, &page(None, 10)).await;
                        assert_eq!(found.unwrap().total, *total);
                    }
                }
                let of_groups = fixture.all_read_of("group%").await - of_groups;
                read.push((
                    of_groups,
                    fixture.all_read_of("memberships").await - everybody,
                ));
            }
            let of_groups = read[0].0;
            let everybody = read[2].1.saturating_sub(read[1].1);
            let case = format!("counted as {counts:?}: {of_groups}, {everybody}");
            // For each of the page and the one after it: 3 rows in each table, and as many looks.
            assert!(of_groups < TIMES * 11 * 20, "{case}");
            assert!(everybody < TIMES * 50, "{case}");
        }
    }

    /// Refusal R17: another organization's are neither among them nor in the number.
    #[tokio::test]
    async fn people_are_listed_by_name_and_counted_in_all() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let names = [
            ("zoe", "a@example.com"),
            ("Éva Lind", "c@example.com"),
            ("eva lind", "B@example.com"),
            ("Eva Lind", "d@example.com"),
            ("Adam", "e@example.com"),
            ("Ödön", "f@example.com"),
            ("Otto", "g@example.com"),
        ];
        let rows: Vec<_> = names
            .iter()
            .map(|(name, address)| format!("(gen_random_uuid(), '{name}', '{address}')"))
            .collect();
        for organization in [a.organization, b.organization] {
            let sql = format!(
                "SET session_replication_role = replica;
                DELETE FROM memberships WHERE organization_id = '{organization}';
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), '{organization}', id, name, address
                FROM (VALUES {}) AS one (id, name, address)",
                rows.join(", ")
            );
            fixture.database.run(sql).await;
        }
        let by = Acting::operator(a.organization);
        let all = async |filter: &MemberFilter, limit| {
            let (mut found, mut next) = (Vec::new(), None);
            for _ in 0..20 {
                let part = store.people(&by, filter, &page(next, limit)).await.unwrap();
                assert!(part.items.len() <= limit.into());
                let shown = part.items.into_iter();
                found.extend(shown.map(|one| format!("{} {}", one.name, one.address)));
                next = part.next;
                if next.is_none() {
                    return (found, part.total);
                }
            }
            panic!("the list has no end");
        };
        let expected = [
            "Adam e@example.com",
            "eva lind B@example.com",
            "Éva Lind c@example.com",
            "Eva Lind d@example.com",
            "Ödön f@example.com",
            "Otto g@example.com",
            "zoe a@example.com",
        ];
        let everybody = MemberFilter::default();
        for limit in [1, 2, 3, 6, 7, 8] {
            let (found, total) = all(&everybody, limit).await;
            assert_eq!(
                (found.as_slice(), total),
                (&expected.map(str::to_owned)[..], 7),
                "{limit}"
            );
        }
        let search = MemberFilter {
            search: Some(Words(vec!["lind".to_owned()])),
            ..MemberFilter::default()
        };
        assert_eq!(all(&search, 2).await.1, 3);
        // What is typed finds whoever stands there, with a mark or without one.
        for (typed, found) in [
            ("eva", 3),
            ("ÉVA", 3),
            ("éva", 3),
            ("evi", 0),
            ("B@EXAMPLE", 1),
        ] {
            let search = MemberFilter {
                search: Some(Words(vec![typed.to_owned()])),
                ..MemberFilter::default()
            };
            assert_eq!(all(&search, 2).await.1, found, "{typed}");
        }
        let end = "UPDATE memberships SET ended_at = now() WHERE name = 'Adam'";
        fixture.database.run(end).await;
        assert_eq!(all(&everybody, 7).await.1, 6);
        let ended = MemberFilter {
            ended: true,
            ..MemberFilter::default()
        };
        assert_eq!(all(&ended, 7).await.1, 7);

        // It goes on in the same place, though the last one is called something else by then.
        let first = store.people(&by, &ended, &page(None, 2)).await.unwrap();
        let renamed = "UPDATE memberships SET name = 'Zz' WHERE name = 'eva lind'";
        fixture.database.run(renamed).await;
        let second = store
            .people(&by, &ended, &page(first.next, 2))
            .await
            .unwrap();
        let names: Vec<_> = second.items.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["Éva Lind", "Eva Lind"]);

        // Those with one role, counted as they are listed.
        let owners = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, id, '{}' FROM memberships
            WHERE organization_id = '{}' AND name IN ('Ödön', 'zoe')",
            a.roles.owner, a.organization
        );
        fixture.database.run(owners).await;
        let owners = MemberFilter {
            role: Some(Role::Owner),
            ..MemberFilter::default()
        };
        let (found, total) = all(&owners, 1).await;
        assert_eq!(found, ["Ödön f@example.com", "zoe a@example.com"]);
        assert_eq!(total, 2);
    }

    /// Somebody without a name stands where their address does.
    #[tokio::test]
    async fn invitations_are_listed_by_name_and_counted_in_all() {
        let fixture = Fixture::create().await;
        let (a, store) = (&fixture.a, &fixture.store);
        let invited = format!(
            "SET session_replication_role = replica; DELETE FROM invitations;
            INSERT INTO invitations (id, organization_id, name, address, role_id, token_hash,
                expires_at)
            SELECT gen_random_uuid(), '{0}', name, address, '{1}', pg_catalog.sha256(address::bytea),
                now() + days * interval '1 day'
            FROM (VALUES ('Zoe', 'a@example.com', 1), (NULL, 'Kim@example.com', 1),
                ('Édith', 'c@example.com', 1), ('Lena', 'd@example.com', -1)) AS one (name, address, days);
            INSERT INTO invitations (id, organization_id, name, address, role_id, token_hash,
                expires_at)
            VALUES (gen_random_uuid(), '{2}', 'Adam', 'e@example.com', '{3}',
                pg_catalog.sha256('e'::bytea), now() + interval '1 day')",
            a.organization, a.roles.member, fixture.b.organization, fixture.b.roles.member
        );
        fixture.database.run(invited).await;
        let by = Acting::operator(a.organization);
        let now = OffsetDateTime::now_utc();
        let list = async |state, after, limit| {
            let filter = InvitationFilter {
                state,
                address: None,
            };
            let found = store
                .invitations(&by, &filter, &page(after, limit), now)
                .await;
            let found = found.unwrap();
            let shown = found.items.into_iter().map(|one| one.address);
            (shown.collect::<Vec<_>>(), found.next, found.total)
        };
        let (first, next, total) = list(None, None, 2).await;
        assert_eq!(
            (first, total),
            (
                vec!["c@example.com".to_owned(), "Kim@example.com".to_owned()],
                4
            )
        );
        let (second, next, total) = list(None, next, 2).await;
        assert_eq!(
            (second, total),
            (
                vec!["d@example.com".to_owned(), "a@example.com".to_owned()],
                4
            )
        );
        assert_eq!(next, None);
        assert_eq!(list(Some(InvitationKind::Open), None, 1).await.2, 3);
        assert_eq!(list(Some(InvitationKind::Expired), None, 1).await.2, 1);
    }
}
