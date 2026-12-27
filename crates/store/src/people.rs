//! People as their organization knows them, which is by their memberships, and whoever is asking.

use std::collections::BTreeSet;

use hallkeep_core::{
    Acting, Actor, Event, GroupId, Invitation, InvitationId, Listed, Member, MemberChanged,
    MemberFilter, MembershipId, Mention, Named, NewLink, OrganizationId, Page, PersonId, Role,
    Thing, Through, Whoami, plain_part,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::error::{Error, Result, Taken};
use crate::invitations::To;
use crate::keys::made_by;
use crate::manage::{listed, mention, missing, rows_of};
use crate::oidc::HAS_SHOWN;
use crate::scope::{AsPerson, InOrganization, System, Tx};
use crate::sessions::hold;
use crate::signin::short_name;

/// $1 is the organization.
macro_rules! select_members {
    ($rest:literal) => {
        concat!(
            "SELECT m.id, m.name::text, m.address::text, m.external_id, m.version, m.created_at,
                m.ended_at, m.changed_at, m.changed_by_membership AS made_by_membership,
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
                    FROM group_members i
                    JOIN groups g ON g.organization_id = i.organization_id AND g.id = i.group_id
                    WHERE i.organization_id = m.organization_id AND i.membership_id = m.id
                ) AS groups
            FROM memberships m WHERE m.organization_id = $1 ",
            $rest
        )
    };
}

fn read(row: &PgRow) -> Result<Member> {
    let roles: Vec<String> = row.try_get("roles")?;
    let Json(groups): Json<Vec<(Uuid, String, String)>> = row.try_get("groups")?;
    let group = |(id, name, title)| Mention {
        id: GroupId::from_uuid(id),
        name,
        title,
    };
    Ok(Member {
        id: MembershipId::from_uuid(row.try_get("id")?),
        name: row.try_get("name")?,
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
    /// Those that show them with this address, which their admins can change at any time.
    pub shown_by: Vec<String>,
    /// They typed the address themselves, or accepted an invitation to it.
    pub gave_it: bool,
    /// When they said that it is not theirs after all.
    pub gave_it_up_at: Option<OffsetDateTime>,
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
    has_left: bool,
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
            shown_by: shown_by
                .map(|place| place.organization.name.clone())
                .collect(),
            gave_it: self.gave_it,
            gave_it_up_at: self.gave_it_up_at,
        }
    }

    fn belongs(&self) -> bool {
        self.places.iter().any(|place| !place.has_left)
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
            };
            tx.record(by.actor(), &event).await?;
            let to = To {
                address: &new.owner,
                name: None,
                role: Role::Owner,
                groups: &[],
            };
            let id = InvitationId::new();
            tx.make_invitation(id, by, &to, link, self.letters_a_day, now)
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
    /// Writes it down in every organization that they belong to, since it counts there, or else in those that
    /// they have left: somewhere it has to be.
    async fn record_of(
        self,
        one: &Candidate,
        event: impl Fn(Named<MembershipId>) -> Event,
    ) -> Result<Self> {
        let mut tx = self;
        let belongs = one.belongs();
        for place in &one.places {
            if belongs && place.has_left {
                continue;
            }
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
                m.ended_at IS NOT NULL AS has_left,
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
            let place = HeldPlace {
                organization: mention(row, ORGANIZATION, OrganizationId::from_uuid)?,
                member: Named {
                    id: MembershipId::from_uuid(row.try_get("member_id")?),
                    name: row.try_get("member_name")?,
                },
                shows_it: row.try_get("shows_it")?,
                has_left: row.try_get("has_left")?,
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
    pub(crate) async fn people(
        &mut self,
        filter: &MemberFilter,
        page: Page<MembershipId>,
    ) -> Result<Listed<Member>> {
        let words = filter.search.as_ref().map(|words| &words.0);
        // A name is as it was typed, and an address is in plain letters.
        let plain: Option<Vec<_>> =
            words.map(|all| all.iter().map(|one| plain_part(one)).collect());
        let rows = sqlx::query(select_members!(
            "AND ($2::uuid IS NULL OR m.id > $2)
            AND ($4::text IS NULL OR m.address_key = lower($4 COLLATE \"C\"))
            AND ($5::uuid IS NULL OR EXISTS (SELECT FROM group_members i
                WHERE i.organization_id = $1 AND i.group_id = $5 AND i.membership_id = m.id))
            AND ($6 OR m.ended_at IS NULL)
            AND NOT EXISTS (SELECT FROM unnest($7::text[], $8::text[]) words (word, plain)
                WHERE strpos(lower(m.name || ' ' || m.address), lower(word)) = 0
                    AND strpos(lower(m.address), lower(plain)) = 0)
            ORDER BY m.id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(MembershipId::as_uuid))
        .bind(rows_of(page))
        .bind(&filter.address)
        .bind(filter.group.map(GroupId::as_uuid))
        .bind(filter.ended)
        .bind(words)
        .bind(plain)
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read)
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

    /// Someone whose membership has not ended.
    pub(crate) async fn person_now(&mut self, id: MembershipId) -> Result<Named<MembershipId>> {
        let person = self.person_here(id).await?;
        if person.ended_at.is_some() {
            return Err(missing(Thing::Person));
        }
        Ok(Named {
            id,
            name: person.name,
        })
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
                let (name, person, address): (String, Uuid, String) = sqlx::query_as(
                    "SELECT name::text, person_id, address::text FROM memberships
                    WHERE organization_id = $1 AND id = $2",
                )
                .bind(self.organization())
                .bind(id.as_uuid())
                .fetch_one(self.connection())
                .await?;
                let has_shown = sqlx::query_scalar(HAS_SHOWN).bind(person).bind(address);
                let has_shown = self.ask_as(PersonId::from_uuid(person), has_shown).await?;
                (name, Some(has_shown))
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
