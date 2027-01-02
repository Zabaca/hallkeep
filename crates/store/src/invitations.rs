//! Invitations, what is done with a membership, and what whoever runs the machine does for people
//! (ticket 13). As in [`crate::manage`], the transactions come first and the queries after them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::{
    Accepted, AccessId, Acting, Actor, AppId, ApprovalId, ApprovalState, BroughtApp, ByName, Event,
    FEW_LETTERS_OF_OWN_CUSTOMER, FailedLetter, Failure, FullySignedIn, GroupId, HadMailbox,
    Holder as GivenTo, INVITATION_LASTS, Invitation, InvitationFailure, InvitationFilter,
    InvitationId, InvitationState, Invitations, Invited, InvitedAs, InvitedThere, InvitedTo, JobId,
    Keeps, KeyId, LETTERS_OF_ONE_OWN_CUSTOMER, LETTERS_TO_ONE_IN_A_DAY, Listed, Made, MailRoute,
    MeansVersion, Member, MemberChange, MembershipId, Mention, NameParts, Named, NewInvitation,
    NewLink, NewMeans, NewPasskey, NewPerson, NotAllowed, NotSentWhy, OPEN_INVITATIONS,
    OWN_LOGIN_GONE, OWN_SERVER_GONE, OfApp, OfLink, Once, Opens, OrganizationId, Page, Permission,
    PersonId, Place, ProofRow, Ref, Role, RoleId, Rules, SENT_AGAIN_AFTER, Sending, SessionId,
    Sorted, Thing, Through, ToJoin, WhoInvited, highest, mailbox, may_invite, still_invites,
    within_makers,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::called::{Called, if_name_in, name_in};
use crate::error::{Error, Result, Taken};
use crate::keys::made_by;
use crate::manage::{Judged, before, listed, mention, missing, role_in, rows_of, sorted};
use crate::organization::expected;
use crate::restored::LETTER_LOST;
use crate::scope::{Anywhere, AsPerson, InOrganization, Joining, Mode, System, Tx};
use crate::sessions::hold;
use crate::tokens::Ended;

/// What an invitation that was over before its letter went out has in the place of an error.
const NOT_NEEDED: &str = "The invitation was over before its letter went out.";
/// The same for one whose link would not work.
const MAY_NOT_NOW: &str = "Whoever invited may not give this any more, so the letter with the link was not sent. Send the invitation again, which makes it yours.";
/// The same for one that waited when its organization ended. The database writes it (migration 0050).
const ENDED_BEFORE: &str =
    "The organization ended before this letter went out. Send the invitation again.";
/// What Hallkeep says of a letter by itself, also of one for the installation's mail server.
const OWN_WORDS: [&str; 5] = [
    NOT_NEEDED,
    MAY_NOT_NOW,
    OWN_SERVER_GONE,
    ENDED_BEFORE,
    LETTER_LOST,
];

/// Whose letters those of an organization are counted with that came of somebody who signed up.
pub(crate) struct CountsFor {
    /// The app that the first one came by.
    pub(crate) app: Uuid,
    /// Whether it has a few letters also when all together have none left. Only one that somebody made by signing up
    /// does: of those that it makes itself there can be any number.
    pub(crate) has_few: bool,
}

impl CountsFor {
    /// After so many within a day.
    fn is_one_of_few(&self, sent: i64) -> bool {
        self.has_few && sent < FEW_LETTERS_OF_OWN_CUSTOMER
    }
}

impl From<InvitationFailure> for Error {
    fn from(failure: InvitationFailure) -> Self {
        Failure::Invitation(failure).into()
    }
}

impl Store {
    async fn invite_to(
        &self,
        by: &Acting,
        new: &NewInvitation,
        app: Option<&Ref<AppId>>,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<Invitation>> {
        self.change(by, Permission::ManagePeople, |mut tx, own| async move {
            let id = InvitationId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let found = tx.invitation(InvitationId::from_uuid(id), now).await;
                return Ok((tx, before(found)?));
            }
            may_invite(own.role(), new.role)?;
            let with_app = match app {
                Some(app) => Some(tx.app_to_bring(own.role(), app).await?),
                None => None,
            };
            let mut groups = Vec::with_capacity(new.groups.len());
            for group in &new.groups {
                groups.push(tx.group(group).await?.id);
            }
            let to = To {
                address: &new.address,
                name: new.name.as_deref(),
                role: new.role,
                groups: &groups,
                with_app: with_app.map(|app| WithApp { app, role: None }),
                by_app: None,
            };
            let mut tx = tx
                .make_invitation(
                    id,
                    (by.actor(), by.through()),
                    &to,
                    &new.link,
                    self.letters_a_day,
                    now,
                )
                .await?;
            let made = tx.invitation(id, now).await?;
            Ok((tx, Made::Now(made)))
        })
        .await
    }
}

impl Invitations for Store {
    async fn invitations(
        &self,
        by: &Acting,
        filter: &InvitationFilter,
        page: &Page<ByName>,
        now: OffsetDateTime,
    ) -> Result<Sorted<Invitation>> {
        self.read(by, |mut tx| async move {
            let invitations = tx.invitations(filter, page, now).await?;
            Ok((tx, invitations))
        })
        .await
    }

    async fn failed_letters(
        &self,
        by: &Acting,
        page: Page<JobId>,
        now: OffsetDateTime,
    ) -> Result<Listed<FailedLetter>> {
        self.read(by, |mut tx| async move {
            let letters = tx.failed_letters(page, now).await?;
            Ok((tx, letters))
        })
        .await
    }

    async fn invitation(
        &self,
        by: &Acting,
        id: InvitationId,
        now: OffsetDateTime,
    ) -> Result<Invitation> {
        self.read(by, |mut tx| async move {
            let invitation = tx.invitation(id, now).await?;
            Ok((tx, invitation))
        })
        .await
    }

    async fn who_left(&self, by: &Acting, address: &str) -> Result<Option<HadMailbox>> {
        self.read(by, |mut tx| async move {
            let left = tx.who_had_the_mailbox(address).await?;
            Ok((tx, left))
        })
        .await
    }

    async fn invite(
        &self,
        by: &Acting,
        new: &NewInvitation,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<Invitation>> {
        self.invite_to(by, new, None, once, now).await
    }

    async fn invite_with_app(
        &self,
        by: &Acting,
        new: &NewInvitation,
        app: &Ref<AppId>,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<Invitation>> {
        self.invite_to(by, new, Some(app), once, now).await
    }

    async fn invite_again(
        &self,
        by: &Acting,
        id: InvitationId,
        link: &NewLink,
        now: OffsetDateTime,
    ) -> Result<Invitation> {
        self.take_away(by, Permission::ManagePeople, |mut tx, own| async move {
            let was = tx.invitation(id, now).await?;
            may_invite(own.role(), was.role)?;
            let with_app = tx.with_app(id).await?;
            tx.end_one(by.actor(), &was, now).await?;
            let groups: Vec<_> = was.groups.iter().map(|group| group.id).collect();
            let to = To {
                address: &was.address,
                name: was.name.as_deref(),
                role: was.role,
                groups: &groups,
                with_app,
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
            let made = tx.invitation(id, now).await?;
            Ok((tx, made, Ended::no_access()))
        })
        .await
    }

    async fn end_invitation(
        &self,
        by: &Acting,
        id: InvitationId,
        now: OffsetDateTime,
    ) -> Result<Invitation> {
        self.take_away(by, Permission::ManagePeople, |mut tx, own| async move {
            let was = tx.invitation(id, now).await?;
            if !own.reaches(was.role) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            tx.end_one(by.actor(), &was, now).await?;
            let is = tx.invitation(id, now).await?;
            Ok((tx, is, Ended::no_access()))
        })
        .await
    }

    async fn change_person(
        &self,
        by: &Acting,
        id: MembershipId,
        version: Option<i64>,
        change: &MemberChange,
    ) -> Result<Member> {
        self.change(by, Permission::ManagePeople, |mut tx, own| async move {
            tx.person_now(id).await?;
            let was = tx.person_here(id).await?;
            // What an owner is called is also what whoever runs the machine finds them by.
            if !own.reaches(highest(&was.roles)) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            expected(version, was.version)?;
            let (becomes, changes) = was.changed(change);
            if changes.is_empty() {
                return Ok((tx, was));
            }
            let is_said: bool = sqlx::query_scalar(
                "SELECT address_said FROM memberships WHERE organization_id = $1 AND id = $2",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .fetch_one(tx.connection())
            .await?;
            if is_said {
                tx.watched.had_said_theirs.insert(id.as_uuid());
            }
            let (person, agent) = match by.actor() {
                Actor::Person(id) => (Some(id.as_uuid()), None),
                Actor::Agent(id) => (None, Some(id.as_uuid())),
                Actor::Operator | Actor::System => (None, None),
            };
            // It can be their own, and in another tab they say that the address is theirs.
            tx.confirm_before_ends().await?;
            sqlx::query(
                "UPDATE memberships SET name = $3, address = $4, version = version + 1,
                    changed_at = clock_timestamp(), changed_by_membership = $5, changed_by_agent = $6,
                    given_name = $7, family_name = $8
                WHERE organization_id = $1 AND id = $2",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .bind(&becomes.name)
            .bind(&becomes.address)
            .bind(person)
            .bind(agent)
            .bind(&becomes.given_name)
            .bind(&becomes.family_name)
            .execute(tx.connection())
            .await?;
            let member = Named {
                id,
                name: becomes.name.clone(),
            };
            let event = Event::MemberChanged { member, changes };
            tx.record(by.actor(), &event).await?;
            let is = tx.person_here(id).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn invited(&self, link: [u8; 32], now: OffsetDateTime) -> Result<Option<Invited>> {
        let found = self.said_by(link).await?;
        Ok(found.filter(|invited| now < invited.expires_at))
    }

    async fn of_link(&self, link: [u8; 32], now: OffsetDateTime) -> Result<Option<OfLink>> {
        let found = self.at_link(link).await?;
        Ok(found.filter(|found| match found {
            OfLink::Says(invited) => now < invited.expires_at,
            OfLink::Waits => true,
        }))
    }

    async fn invited_as(
        &self,
        invited: &Invited,
        person: PersonId,
        by: Option<&FullySignedIn>,
    ) -> Result<InvitedAs> {
        self.in_organization(invited.organization, |mut tx| async move {
            if let Some((_, None)) = tx.place_of(person).await? {
                return Ok((tx.anywhere(), InvitedAs::MemberAlready));
            }
            let (tx, joins) = tx.joins_with(person, by, &invited.address).await?;
            let own = tx.as_person(person).await?;
            Ok((own.anywhere(), InvitedAs::CanJoin(joins)))
        })
        .await
    }

    async fn join_as_new(
        &self,
        link: [u8; 32],
        new: &NewPerson,
        now: OffsetDateTime,
    ) -> Result<Accepted> {
        let Some(invited) = self.said_by(link).await? else {
            return Ok(Accepted::LinkOver);
        };
        let id = invited.organization;
        let joined = self.change_in(id, None, |tx| async move {
            let (tx, found) = tx.invitation_to_use(&link, now).await?;
            let Some(used) = found else {
                return Ok((tx.anywhere(), Accepted::LinkOver));
            };
            if new.means.is_password() && !used.by_mail {
                return Ok((tx.anywhere(), Accepted::NeedsPasskey));
            }
            let (tx, takes) = tx.takes_in_new(&used).await?;
            if !takes {
                return Ok((tx.anywhere(), Accepted::LinkOver));
            }
            let brings = Brings {
                person: new.id,
                name: &new.name,
                parts: &new.parts,
                means: Some(&new.means),
                address: &used.address,
                has_shown_address: used.by_mail,
            };
            let (mut tx, member) = tx.new_person(&brings, now).await?;
            let Some(member) = member else {
                return Ok((tx.anywhere(), Accepted::IsKnown));
            };
            tx.use_up(&used, member, now).await?;
            Ok((tx.anywhere(), Accepted::Joined))
        });
        match joined.await {
            // Somebody else has shown at the same moment that it is theirs.
            Err(Error::Taken(Taken::Address)) => Ok(Accepted::IsKnown),
            joined => joined,
        }
    }

    async fn join(
        &self,
        link: [u8; 32],
        by: &FullySignedIn,
        keeps: &Keeps,
        passkey: Option<&NewPasskey>,
        parts: &NameParts,
        now: OffsetDateTime,
    ) -> Result<Accepted> {
        let Some(invited) = self.said_by(link).await? else {
            return Ok(Accepted::LinkOver);
        };
        let (id, person) = (invited.organization, by.person());
        let joined = self.change_in(id, None, |tx| async move {
            let (mut tx, found) = tx.invitation_to_use(&link, now).await?;
            let Some(used) = found else {
                return Ok((tx, Accepted::LinkOver));
            };
            // Looked at when this is saved: whoever ends the session after that ends one of a member.
            tx.is_by(person, Some(by.session()));
            let place = tx.place_of(person).await?;
            match place {
                Some((_, None)) => return Ok((tx, Accepted::MemberAlready)),
                Some((_, Some(last_ended_at))) if !used.brings_back(last_ended_at) => {
                    return Ok((tx, Accepted::LinkOver));
                }
                Some(_) => {}
                None => {
                    let takes;
                    (tx, takes) = tx.takes_in_new(&used).await?;
                    if !takes {
                        return Ok((tx, Accepted::LinkOver));
                    }
                }
            }
            let settles = Settles { by, keeps, passkey };
            let (mut own, why_not) = tx.settle(&settles, &used.address, now).await?;
            if let Some(why_not) = why_not {
                return Ok((own.in_organization(id).await?, why_not));
            }
            let name = match &used.name {
                Some(name) => name.clone(),
                None => own.name().await?,
            };
            let mut joining = own.joining(id, person).await?;
            let membership = match place {
                Some((id, _)) => {
                    joining.begin_again(id, &name, &used).await?;
                    id
                }
                None => joining.join_as(&name, &used.address, true).await?,
            };
            // Also when they give none: what somebody who came back was called before stands beside another
            // name now.
            joining.set_name_parts(membership, parts).await?;
            let mut tx = joining.in_organization(id).await?;
            let member = Named {
                id: membership,
                name,
            };
            tx.use_up(&used, member, now).await?;
            Ok((tx, Accepted::Joined))
        });
        match joined.await {
            // They signed out meanwhile, or were disabled.
            Err(Error::NotAllowed(NotAllowed::Permission)) => Ok(Accepted::SignedOut),
            joined => joined,
        }
    }
}

/// What somebody new brings along.
pub(crate) struct Brings<'a> {
    pub person: PersonId,
    pub name: &'a str,
    pub parts: &'a NameParts,
    /// None for whoever signs in by a code to their address.
    pub means: Option<&'a NewMeans>,
    pub address: &'a str,
    /// Whether something came back that went there by the installation's own mail server.
    pub has_shown_address: bool,
}

/// What somebody says who signs in here already and begins to belong to one more organization.
pub(crate) struct Settles<'a> {
    pub by: &'a FullySignedIn,
    pub keeps: &'a Keeps,
    pub passkey: Option<&'a NewPasskey>,
}

/// Whom to invite.
pub(crate) struct To<'a> {
    pub address: &'a str,
    pub name: Option<&'a str>,
    pub role: Role,
    pub groups: &'a [GroupId],
    pub with_app: Option<WithApp>,
    /// The app whose key invites, at a customer of it. Nobody there does then, and the limits hold all the same.
    pub by_app: Option<Mention<AppId>>,
}

/// The app that who joins by an invitation has at once, and a role in it if it brings one (ticket 42).
#[derive(Clone, Copy)]
pub(crate) struct WithApp {
    pub app: AppId,
    pub role: Option<RoleId>,
}

/// An invitation that somebody accepts.
pub(crate) struct Used {
    id: InvitationId,
    pub address: String,
    pub name: Option<String>,
    pub role: Role,
    pub by_mail: bool,
    letter: Option<JobId>,
    pub created_at: OffsetDateTime,
    /// Whoever wrote the address. Neither when that was whoever runs the machine, or an app's key.
    by_member: Option<Uuid>,
    by_agent: Option<Uuid>,
    by_app_key: bool,
}

impl Used {
    /// Whether it brings back somebody who was ended here at that time. None that an app's key made does: what
    /// the organization took from somebody is not the app's to give back. Nor does one that is from before,
    /// since whoever left could have seen it, or made it.
    pub(crate) fn brings_back(&self, ended: OffsetDateTime) -> bool {
        !self.by_app_key && self.created_at > ended
    }
}

/// Who invited, as their row says it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum MadeBy {
    Person(MembershipId),
    /// With this key.
    Agent(KeyId),
    /// Whoever runs the machine.
    Operator,
    /// An agent, and nobody knows with which key.
    Unknown,
}

impl MadeBy {
    fn of(row: &PgRow) -> Result<Self> {
        let id = |column| row.try_get::<Option<Uuid>, _>(column);
        Ok(
            match (
                id("made_by_membership")?,
                id("made_by_agent")?,
                id("made_with")?,
            ) {
                (Some(member), _, _) => Self::Person(MembershipId::from_uuid(member)),
                (None, Some(_), Some(key)) => Self::Agent(KeyId::from_uuid(key)),
                (None, Some(_), None) => Self::Unknown,
                (None, None, _) => Self::Operator,
            },
        )
    }
}

/// What whoever invited may do at this moment.
#[derive(Clone, Copy)]
struct Stands {
    role: Option<Role>,
    /// When their membership last ended, if they left and came back. What they did before counts no more.
    came_back_after: Option<OffsetDateTime>,
}

impl Stands {
    fn role_for(self, created_at: OffsetDateTime) -> Option<Role> {
        let is_from_before = |ended: OffsetDateTime| created_at <= ended;
        self.role
            .filter(|_| !self.came_back_after.is_some_and(is_from_before))
    }
}

/// $1 is the organization.
macro_rules! invitations_like {
    () => {
        "($2::text IS NULL OR i.address_key = lower($2 COLLATE \"C\"))
        AND ($3::text IS NULL OR $3 = CASE
            WHEN i.used_at IS NOT NULL THEN 'accepted'
            WHEN i.revoked_at IS NOT NULL THEN 'ended'
            WHEN i.expires_at <= $4 THEN 'expired'
            ELSE 'open' END)"
    };
}

// Each group is looked up by itself, or Postgres reads all that the organization has for each invitation.
macro_rules! select_invitations {
    ($($rest:expr),*) => {
        concat!(
            "SELECT i.id, i.name_key, i.address_key, i.address::text, i.name::text, r.key::text AS role, i.created_at,
                i.expires_at, i.used_at, i.revoked_at, i.by_mail, i.counted, i.letter_id,
                i.made_by_membership, i.made_by_agent, i.made_with, i.by_app_key,
                coalesce(m.name::text, a.name::text) AS made_by_name,
                (SELECT coalesce(jsonb_agg(jsonb_build_array(g.id, g.name, g.title)
                        ORDER BY g.name), '[]')
                    FROM invitation_groups n
                    JOIN LATERAL (SELECT * FROM groups WHERE id = n.group_id OFFSET 0) g
                        ON g.organization_id = n.organization_id
                    WHERE n.organization_id = i.organization_id AND n.invitation_id = i.id
                ) AS groups,
                given.id AS app_id, given.name::text AS app_name, given.title::text AS app_title,
                j.done_at AS letter_done_at, j.last_error AS letter_error,
                j.created_at AS letter_created_at, j.next_at AS letter_next_at,
                j.refusals > 0 AS letter_refused, j.unsure > 0 AS letter_unsure
            FROM invitations i
            JOIN roles r ON r.organization_id = i.organization_id AND r.id = i.role_id
            LEFT JOIN memberships m
                ON m.organization_id = i.organization_id AND m.id = i.made_by_membership
            LEFT JOIN agents a ON a.organization_id = i.organization_id AND a.id = i.made_by_agent
            LEFT JOIN jobs j ON j.organization_id = i.organization_id AND j.id = i.letter_id
            LEFT JOIN LATERAL (SELECT * FROM apps WHERE id = i.gives_app OFFSET 0) given ON true
            WHERE i.organization_id = $1 ",
            $($rest),*
        )
    };
}

/// What came of the letter. What the installation's own mail server says is not told, only whether it
/// may have sent this letter, refused it, or something else is wrong.
fn sending(row: &PgRow) -> Result<Sending> {
    if row.try_get::<Option<Uuid>, _>("letter_id")?.is_none() {
        return Ok(Sending::ByHand);
    }
    let error: Option<String> = row.try_get("letter_error")?;
    let was = |column| row.try_get::<Option<bool>, _>(column);
    let is_refused = was("letter_refused")?.unwrap_or(false);
    let is_unsure = was("letter_unsure")?.unwrap_or(false);
    let by_mail: bool = row.try_get("by_mail")?;
    let why = error.map(|error| {
        if !by_mail || OWN_WORDS.contains(&&*error) {
            NotSentWhy::Said(error)
        } else if is_unsure {
            NotSentWhy::InstallationUnsure
        } else if is_refused {
            NotSentWhy::InstallationRefused
        } else {
            NotSentWhy::Installation
        }
    });
    let done_at: Option<OffsetDateTime> = row.try_get("letter_done_at")?;
    Ok(match (done_at, why) {
        (None, why) => Sending::Waiting { why },
        (Some(at), None) => Sending::Sent(at),
        (Some(_), why) => Sending::NotSent { why },
    })
}

impl Store {
    /// Why the letter of an invitation is not to go out, if it is not: its link would not work, or it was not
    /// counted and `is_counted` says that whatever goes there now is. Of a letter that is no invitation's
    /// nothing is said.
    pub async fn letter_held_back(
        &self,
        organization: OrganizationId,
        letter: JobId,
        is_counted: bool,
        now: OffsetDateTime,
    ) -> Result<Option<&'static str>> {
        self.in_organization(organization, |mut tx| async move {
            let row = sqlx::query(select_invitations!("AND i.letter_id = $2"))
                .bind(tx.organization())
                .bind(letter.as_uuid())
                .fetch_optional(tx.connection())
                .await?;
            let Some(row) = row else {
                return Ok((tx, None));
            };
            let (one, made_by) = (read(&row)?, MadeBy::of(&row)?);
            let one = tx.judged(one, made_by, &mut BTreeMap::new(), now).await?;
            let was_counted: bool = row.try_get("counted")?;
            let why = match one.state {
                InvitationState::Open => (is_counted && !was_counted).then_some(OWN_LOGIN_GONE),
                InvitationState::Suspended => Some(MAY_NOT_NOW),
                InvitationState::Accepted(_)
                | InvitationState::Ended(_)
                | InvitationState::Expired => Some(NOT_NEEDED),
            };
            Ok((tx, why))
        })
        .await
    }

    /// What a link says, also one whose time is over. Anyone can make one up.
    async fn said_by(&self, link: [u8; 32]) -> Result<Option<Invited>> {
        Ok(match self.at_link(link).await? {
            Some(OfLink::Says(invited)) => Some(*invited),
            Some(OfLink::Waits) | None => None,
        })
    }

    /// What there is of a link, asked in one with all others that are asked at the same moment.
    async fn at_link(&self, link: [u8; 32]) -> Result<Option<OfLink>> {
        let found = self.together(
            |store| &store.pages.invitations,
            link,
            Self::find_invitations,
        );
        found.await
    }

    /// What the links that were not used or ended say, and which of the others wait for a yes.
    async fn find_invitations(self, links: Vec<[u8; 32]>) -> Result<HashMap<[u8; 32], OfLink>> {
        let links: &Vec<&[u8]> = &links.iter().map(|link| &link[..]).collect();
        let store = self.clone();
        // At one moment: a yes is either saved for all that is asked here, or for none of it.
        let found = self.run(
            Mode::OneMoment,
            System::FindInvitation,
            |mut tx| async move {
                let there: Vec<(Uuid, [u8; 32])> = sqlx::query_as(
                    "SELECT organization_id, token_hash::bytea FROM invitations
                WHERE token_hash = ANY($1) AND used_at IS NULL AND revoked_at IS NULL",
                )
                .bind(links)
                .fetch_all(tx.connection())
                .await?;
                // An agent has these already, and asked for the invitation that would have them. Both are
                // asked before the transaction goes into an organization, after which it looks in that one
                // alone.
                let waiting: Vec<(Uuid, Uuid, [u8; 32])> = sqlx::query_as(
                    "SELECT organization_id, id, link_hash::bytea FROM approvals
                WHERE link_hash = ANY($1) AND answered_at IS NULL",
                )
                .bind(links)
                .fetch_all(tx.connection())
                .await?;
                let (mut tx, mut found) = (tx.anywhere(), HashMap::new());
                // The app that each of these brings, of those that bring one.
                let mut brought = Vec::new();
                for (organization, link) in there {
                    let organization = OrganizationId::from_uuid(organization);
                    let inside = tx.in_organization(organization).await?;
                    let (mut inside, invited) = inside.invited(&link).await?;
                    let Some((used, expires_at)) = invited else {
                        tx = inside.anywhere();
                        continue;
                    };
                    let to = inside.settings(None).await?.organization.title;
                    let rules = inside.rules(None).await?.rules;
                    let look = inside.look_set(None).await?;
                    let was_here = inside.who_left(&used.address).await?.is_some();
                    let app = inside.brought_app(&link).await?;
                    let opens = inside.opens_by_groups(&link).await?;
                    let (inside, customer_of) = inside.customer_of_what().await?;
                    let mut finding = inside.enter(System::FindPerson).await?;
                    let mut holder = Holder::Nobody;
                    if used.by_mail {
                        (finding, holder) = finding.holder(&used.address).await?;
                    }
                    let invited = Invited {
                        organization,
                        to: to.clone(),
                        address: used.address,
                        name: used.name,
                        is_known: holder == Holder::Stays,
                        has_left: matches!(holder, Holder::Left(_)),
                        was_here,
                        by_mail: used.by_mail,
                        takes: rules.methods,
                        shown: OfApp { owner: to, look },
                        expires_at,
                        app: app.map(|(id, to)| {
                            brought.push((link, id));
                            to
                        }),
                        opens,
                        customer_of,
                    };
                    found.insert(link, OfLink::Says(Box::new(invited)));
                    tx = finding.anywhere();
                }
                let now = OffsetDateTime::now_utc();
                for (organization, approval, link) in waiting {
                    let organization = OrganizationId::from_uuid(organization);
                    let mut inside = tx.in_organization(organization).await?;
                    let approval = inside.approval(ApprovalId::from_uuid(approval), now);
                    // One whose day is over, or whose agent has ended, is over like any other link.
                    if approval.await?.state == ApprovalState::Waits {
                        found.insert(link, OfLink::Waits);
                    }
                    tx = inside.anywhere();
                }
                Ok((tx, (found, brought)))
            },
        );
        let (mut found, brought) = found.await?;
        // One that brings an app looks as that app's sign-in does, and never as the organization that is
        // joined: in the app's look, over its owner's. It is read as for that sign-in, once for all of these.
        if !brought.is_empty() {
            let apps = brought.iter().map(|(_, app)| *app).collect();
            let shown = store.apps_shown(apps).await?;
            for (link, app) in brought {
                if let Some(OfLink::Says(invited)) = found.get_mut(&link) {
                    invited.shown = shown.get(&app).cloned().unwrap_or_default();
                }
            }
        }
        Ok(found)
    }
}

impl Tx<InOrganization> {
    pub(crate) async fn invitations(
        &mut self,
        filter: &InvitationFilter,
        page: &Page<ByName>,
        now: OffsetDateTime,
    ) -> Result<Sorted<Invitation>> {
        let state = filter.state.map(|state| state.as_str());
        let total = sqlx::query_scalar(concat!(
            "SELECT count(*) FROM invitations i WHERE i.organization_id = $1 AND ",
            invitations_like!()
        ))
        .bind(self.organization())
        .bind(&filter.address)
        .bind(state)
        .bind(now)
        .fetch_one(self.connection())
        .await?;
        let after = page.after.as_ref();
        let rows = sqlx::query(select_invitations!(
            "AND ",
            invitations_like!(),
            " AND ($5::text IS NULL OR (i.name_key, i.address_key, i.id) > ($5, $6, $7))
            ORDER BY i.name_key, i.address_key, i.id LIMIT $8"
        ))
        .bind(self.organization())
        .bind(&filter.address)
        .bind(state)
        .bind(now)
        .bind(after.map(|after| &after.name))
        .bind(after.map(|after| &after.address))
        .bind(after.map(|after| after.id))
        .bind(rows_of(page))
        .fetch_all(self.connection())
        .await?;
        let rows = sorted(rows, page.limit, total, |row| {
            Ok((read(row)?, MadeBy::of(row)?))
        })?;
        let mut stands = BTreeMap::new();
        let mut items = Vec::with_capacity(rows.items.len());
        for (one, made_by) in rows.items {
            items.push(self.judged(one, made_by, &mut stands, now).await?);
        }
        Ok(Sorted {
            items,
            next: rows.next,
            total: rows.total,
        })
    }

    async fn failed_letters(
        &mut self,
        page: Page<JobId>,
        now: OffsetDateTime,
    ) -> Result<Listed<FailedLetter>> {
        // The letters are found first, and then the invitation of each. A letter outlives its invitation by
        // some days, and then nobody can say any more whom it was for.
        let rows = sqlx::query(select_invitations!(
            "AND i.letter_id = ANY (ARRAY(
                SELECT f.id FROM jobs f
                WHERE f.organization_id = $1 AND f.kind IN ('send_mail', 'send_own_mail')
                    AND f.last_error IS NOT NULL AND f.last_error <> $4
                    AND ($2::uuid IS NULL OR f.id < $2)
                    AND EXISTS (SELECT FROM invitations o
                        WHERE o.organization_id = $1 AND o.letter_id = f.id)
                ORDER BY f.id DESC LIMIT $3))
            ORDER BY i.letter_id DESC"
        ))
        .bind(self.organization())
        .bind(page.after.map(JobId::as_uuid))
        .bind(rows_of(&page))
        .bind(NOT_NEEDED)
        .fetch_all(self.connection())
        .await?;
        let mut letters = listed(rows, page.limit, failed_letter)?;
        for letter in &mut letters.items {
            // Its turn has come already, and what it goes to does not answer.
            letter.again_at = letter.again_at.filter(|at| *at > now);
        }
        Ok(letters)
    }

    pub(crate) async fn invitation(
        &mut self,
        id: InvitationId,
        now: OffsetDateTime,
    ) -> Result<Invitation> {
        let row = sqlx::query(select_invitations!("AND i.id = $2"))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?
            .ok_or(missing(Thing::Invitation))?;
        let (one, made_by) = (read(&row)?, MadeBy::of(&row)?);
        self.judged(one, made_by, &mut BTreeMap::new(), now).await
    }

    /// Says of one that nobody accepted or ended whether its link works. `stands` holds what is known of
    /// those who invited.
    async fn judged(
        &mut self,
        mut one: Invitation,
        made_by: MadeBy,
        stands: &mut BTreeMap<MadeBy, Stands>,
        now: OffsetDateTime,
    ) -> Result<Invitation> {
        if one.state != InvitationState::Open {
            return Ok(one);
        }
        if one.expires_at <= now {
            one.state = InvitationState::Expired;
            return Ok(one);
        }
        let of_maker = match stands.get(&made_by) {
            Some(stands) => *stands,
            None => {
                let now = self.stands(made_by).await?;
                stands.insert(made_by, now);
                now
            }
        };
        let by = of_maker.role_for(one.created_at);
        if !still_invites(by, one.role) {
            one.state = InvitationState::Suspended;
        }
        Ok(one)
    }

    /// What whoever invited may do now. A key that has expired says nothing against its agent, who gets
    /// one after the other. One that was ended does: it may have been stolen.
    async fn stands(&mut self, made_by: MadeBy) -> Result<Stands> {
        let nobody = Stands {
            role: None,
            came_back_after: None,
        };
        match made_by {
            MadeBy::Operator => Ok(Stands {
                role: Some(Role::Owner),
                ..nobody
            }),
            MadeBy::Unknown => Ok(nobody),
            MadeBy::Agent(key) => {
                let own: Option<String> = sqlx::query_scalar(
                    "SELECT r.key::text FROM keys k
                    JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
                    JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
                    WHERE k.organization_id = $1 AND k.id = $2 AND k.ended_at IS NULL
                        AND a.ended_at IS NULL",
                )
                .bind(self.organization())
                .bind(key.as_uuid())
                .fetch_optional(self.connection())
                .await?;
                let Some(own) = own else { return Ok(nobody) };
                let (makers, _) = self.makers_of(key).await?;
                Ok(Stands {
                    role: within_makers(role(&own)?, &makers),
                    ..nobody
                })
            }
            MadeBy::Person(id) => {
                let row = sqlx::query(
                    "SELECT m.person_id, m.last_ended_at, ARRAY(
                        SELECT r.key::text FROM membership_roles h
                        JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                        WHERE h.organization_id = m.organization_id AND h.membership_id = m.id)
                        AS held
                    FROM memberships m
                    WHERE m.organization_id = $1 AND m.id = $2 AND m.ended_at IS NULL",
                )
                .bind(self.organization())
                .bind(id.as_uuid())
                .fetch_optional(self.connection())
                .await?;
                let Some(row) = row else { return Ok(nobody) };
                let person = PersonId::from_uuid(row.try_get("person_id")?);
                if self.enabled(&BTreeSet::from([person])).await?.is_empty() {
                    return Ok(nobody);
                }
                let held: Vec<String> = row.try_get("held")?;
                let held = held.iter().map(|name| role(name));
                let held: BTreeSet<Role> = held.collect::<Result<_, _>>()?;
                Ok(Stands {
                    role: Some(highest(&held)),
                    came_back_after: row.try_get("last_ended_at")?,
                })
            }
        }
    }

    /// Makes one, unless its address belongs to somebody here or is invited already. Of anybody who is
    /// not here it asks nothing.
    pub(crate) async fn make_invitation(
        mut self,
        id: InvitationId,
        (by, through): (Actor, Through),
        to: &To<'_>,
        link: &NewLink,
        letters_a_day: i64,
        now: OffsetDateTime,
    ) -> Result<Self> {
        let is_operator = through == Through::Machine && to.by_app.is_none();
        self.may_be_invited(to.address, now).await?;
        let by_mail = link
            .letter
            .as_ref()
            .is_some_and(|letter| letter.through == MailRoute::Installation);
        // Whether there is a login is read here, where nobody changes it until this is saved.
        let counted = by_mail || (link.letter.is_some() && !self.has_own_login().await?);
        if !is_operator {
            let letters_a_day = counted.then_some(letters_a_day);
            self = self.within_limits(to.address, letters_a_day, now).await?;
        }
        let (membership, agent) = match by {
            Actor::Person(id) => (Some(id.as_uuid()), None),
            Actor::Agent(id) => (None, Some(id.as_uuid())),
            Actor::Operator | Actor::System => (None, None),
        };
        let with = match through {
            Through::Key(key) => Some(key.as_uuid()),
            Through::Session { .. } | Through::Machine => None,
        };
        // The time is that of the clock here, as with the end of a membership that it is held against.
        let made = sqlx::query(
            "INSERT INTO invitations (organization_id, id, address, name, role_id, token_hash,
                expires_at, by_mail, letter_id, made_by_membership, made_by_agent, made_with,
                counted, created_at, gives_app, gives_role, by_app_key)
            SELECT organization_id, $2, $3, $4, id, $6, $7, $8, $9, $10, $11, $12, $13,
                clock_timestamp(), $14, $15, $16
            FROM roles WHERE organization_id = $1 AND app_id IS NULL AND key = $5",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(to.address)
        .bind(to.name)
        .bind(to.role.as_str())
        .bind(link.hash.as_slice())
        .bind(now + INVITATION_LASTS)
        .bind(by_mail)
        .bind(link.letter.as_ref().map(|letter| letter.job.id.as_uuid()))
        .bind(membership)
        .bind(agent)
        .bind(with)
        .bind(counted)
        .bind(to.with_app.map(|with| with.app.as_uuid()))
        .bind(to.with_app.and_then(|with| with.role).map(RoleId::as_uuid))
        .bind(to.by_app.is_some())
        .execute(self.connection())
        .await?;
        if made.rows_affected() == 0 {
            return Err(Error::Reference);
        }
        let groups: Vec<_> = to.groups.iter().map(|group| group.as_uuid()).collect();
        sqlx::query(
            "INSERT INTO invitation_groups (organization_id, invitation_id, group_id)
            SELECT DISTINCT $1::uuid, $2::uuid, one FROM unnest($3::uuid[]) AS one",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(&groups)
        .execute(self.connection())
        .await?;
        if let Some(letter) = &link.letter {
            self.queue(&letter.job).await?;
        }
        let app_role = match to.with_app.and_then(|with| with.role) {
            Some(role) => {
                let name = sqlx::query_scalar("SELECT key::text FROM roles WHERE id = $1");
                let name = name.bind(role.as_uuid());
                Some(name.fetch_one(self.connection()).await?)
            }
            None => None,
        };
        let made = self.invitation(id, now).await?;
        let event = Event::InvitationMade {
            invitation: id,
            address: made.address,
            role: made.role,
            groups: made.groups,
            app: made.app,
            app_role,
            by_hand: link.letter.is_none(),
            handed: link.handed,
            by_app: to.by_app.clone(),
        };
        if let Some(name) = to.name {
            self.watched.saw_named(name);
        }
        self.record(by, &event).await?;
        Ok(self)
    }

    /// Looks only at what the organization itself wrote down.
    async fn may_be_invited(&mut self, address: &str, now: OffsetDateTime) -> Result<()> {
        let member: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM memberships WHERE organization_id = $1 AND ended_at IS NULL
                AND address_key = lower($2 COLLATE \"C\") ORDER BY id LIMIT 1",
        )
        .bind(self.organization())
        .bind(address)
        .fetch_optional(self.connection())
        .await?;
        if let Some(id) = member {
            return Err(InvitationFailure::MemberAlready(MembershipId::from_uuid(id)).into());
        }
        let open: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM invitations WHERE organization_id = $1
                AND address_key = lower($2 COLLATE \"C\")
                AND used_at IS NULL AND revoked_at IS NULL AND expires_at > $3
            ORDER BY id LIMIT 1",
        )
        .bind(self.organization())
        .bind(address)
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        match open {
            Some(id) => Err(InvitationFailure::InvitedAlready(InvitationId::from_uuid(id)).into()),
            None => Ok(()),
        }
    }

    /// Whoever belonged here with this address last, of those who have left. As with
    /// [`Self::may_be_invited`], it is what the organization itself wrote down.
    pub(crate) async fn who_left(&mut self, address: &str) -> Result<Option<Named<MembershipId>>> {
        let left: Option<(Uuid, Called)> = sqlx::query_as(
            "SELECT id, name::text FROM memberships WHERE organization_id = $1
                AND ended_at IS NOT NULL
                AND address_key = lower($2 COLLATE \"C\")
            ORDER BY ended_at DESC, id LIMIT 1",
        )
        .bind(self.organization())
        .bind(address)
        .fetch_optional(self.connection())
        .await?;
        Ok(left.map(|(id, Called(name))| Named {
            id: MembershipId::from_uuid(id),
            name,
        }))
    }

    /// The same for whoever invites, who reads it: also by an address that they had here before, or by one that differs
    /// in what stands behind a `+`, since the apps may still know them by either. Nobody is kept out by it, and whoever
    /// has the link is told only of the very address ([`Self::who_left`]).
    async fn who_had_the_mailbox(&mut self, address: &str) -> Result<Option<HadMailbox>> {
        let theirs = mailbox(address);
        let domain = theirs.rsplit_once('@').map_or("", |(_, domain)| domain);
        // Both are one, as `mailbox` has it.
        let domains = match domain {
            "gmail.com" => vec![domain, "googlemail.com"],
            _ => vec![domain],
        };
        // The last address of each first, and then the ones from before.
        let had: Vec<(Uuid, Called, String)> = sqlx::query_as(
            "SELECT m.id, m.name::text, had.address FROM memberships m
            CROSS JOIN LATERAL unnest(m.address_key || m.earlier_addresses)
                WITH ORDINALITY AS had (address, place)
            WHERE m.organization_id = $1 AND m.ended_at IS NOT NULL
                AND split_part(had.address, '@', 2) = ANY ($2)
            ORDER BY m.ended_at DESC, m.id, had.place",
        )
        .bind(self.organization())
        .bind(&domains)
        .fetch_all(self.connection())
        .await?;
        let same = |one: &&(Uuid, Called, String)| one.2.eq_ignore_ascii_case(address);
        let found = had.iter().find(same);
        let found = found.or_else(|| had.iter().find(|(.., one)| mailbox(one) == theirs));
        Ok(found.map(|(id, Called(name), address)| HadMailbox {
            who: Named {
                id: MembershipId::from_uuid(*id),
                name: name.clone(),
            },
            address: address.clone(),
        }))
    }

    /// `letters_a_day` is None for one that brings no letter which is counted.
    async fn within_limits(
        mut self,
        address: &str,
        letters_a_day: Option<i64>,
        now: OffsetDateTime,
    ) -> Result<Self> {
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM invitations WHERE organization_id = $1
                AND used_at IS NULL AND revoked_at IS NULL AND expires_at > $2",
        )
        .bind(self.organization())
        .bind(now)
        .fetch_one(self.connection())
        .await?;
        if open >= OPEN_INVITATIONS {
            return Err(InvitationFailure::TooManyOpen.into());
        }
        let Some(letters_a_day) = letters_a_day else {
            return Ok(self);
        };
        let (all, to_one) = self.letters_sent(address, now).await?;
        if to_one >= LETTERS_TO_ONE_IN_A_DAY {
            return Err(InvitationFailure::TooManyLettersToOne.into());
        }
        if all >= letters_a_day {
            return Err(InvitationFailure::TooManyLetters(letters_a_day).into());
        }
        self.within_limits_of_own(all, now).await
    }

    /// One letter more, after `invited` to people here within a day, where this organization came of somebody who
    /// signed up. The letters to the owners of its own customers are its own as well, so a second app is no way to
    /// write to more people.
    async fn within_limits_of_own(mut self, invited: i64, now: OffsetDateTime) -> Result<Self> {
        let Some(counts) = self.counts_for().await? else {
            return Ok(self);
        };
        let all = invited + self.customers_made(now).await?;
        if all >= LETTERS_OF_ONE_OWN_CUSTOMER {
            let most = InvitationFailure::TooManyLettersOfOwn(LETTERS_OF_ONE_OWN_CUSTOMER);
            return Err(most.into());
        }
        let here = OrganizationId::from_uuid(self.organization());
        let (tx, next) = self
            .counts_with_all_own(counts.app, counts.is_one_of_few(all), now)
            .await?;
        if let Some(next) = next {
            return Err(InvitationFailure::TooManyLettersOfAll(next - now).into());
        }
        tx.in_organization(here).await
    }

    /// The same for the letter to the owner of a customer that is made here.
    pub(crate) async fn may_write_to_an_owner(mut self, now: OffsetDateTime) -> Result<Self> {
        let (invited, _) = self.letters_sent("", now).await?;
        self.within_limits_of_own(invited, now).await
    }

    /// The app whose customers the letters of this organization are counted with, where somebody has made it by signing
    /// up, or where it is a customer of one that came of that. Nobody else has looked at it.
    pub(crate) async fn counts_for(&mut self) -> Result<Option<CountsFor>> {
        let counts = "SELECT counts_for, app_id IS NOT NULL FROM customers_by_sign_up WHERE organization_id = $1";
        let counts = sqlx::query_as(counts).bind(self.organization());
        let counts: Option<(Uuid, bool)> = counts.fetch_optional(self.connection()).await?;
        Ok(counts.map(|(app, has_few)| CountsFor { app, has_few }))
    }

    /// Whether one more recovery can be started for somebody who belongs here. How many letters went out
    /// in all is no matter: nobody waits to get back in because many were invited.
    pub(crate) async fn has_room_for_recovery(
        &mut self,
        member: MembershipId,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.hold_still().await?;
        let address: String = sqlx::query_scalar(
            "SELECT address::text FROM memberships WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let (_, to_one) = self.letters_sent(&address, now).await?;
        if to_one >= LETTERS_TO_ONE_IN_A_DAY {
            return Err(Failure::TooManyRecoveries.into());
        }
        Ok(())
    }

    /// How many letters that are counted went out within a day, or are to, and how many of them to this
    /// address. A letter counts once more for each time that it was sent, or is to be,
    /// because the mail server did not say whether it took it. Those count as long as the last of them
    /// does, so there are never more than this says. A recovery that an admin started counts as one to the
    /// address that is shown of the person. It is looked up in the audit log, which is kept for longer.
    pub(crate) async fn letters_sent(
        &mut self,
        address: &str,
        now: OffsetDateTime,
    ) -> Result<(i64, i64)> {
        let most = i32::try_from(SENT_AGAIN_AFTER.len()).unwrap_or(i32::MAX);
        let sent = sqlx::query_as(
            "SELECT coalesce(sum(letters), 0)::bigint,
                coalesce(sum(letters) FILTER (WHERE is_to_one), 0)::bigint
            FROM (SELECT (i.created_at > $3)::integer + CASE
                    WHEN coalesce(j.done_at, j.next_at) > $3 THEN least(j.unsure, $4)
                    ELSE 0 END AS letters,
                i.address_key = lower($2 COLLATE \"C\") AS is_to_one
                FROM invitations i
                LEFT JOIN jobs j ON j.organization_id = i.organization_id AND j.id = i.letter_id
                WHERE i.organization_id = $1 AND i.counted AND i.created_at > $5
                UNION ALL
                SELECT 1, EXISTS (SELECT FROM memberships m WHERE m.organization_id = $1
                    AND m.id::text = l.details #>> '{member,id}'
                    AND m.address_key = lower($2 COLLATE \"C\"))
                FROM audit_log l
                WHERE l.organization_id = $1 AND l.kind = 'recovery_started' AND l.at > $3) sent",
        )
        .bind(self.organization())
        .bind(address)
        .bind(now - Duration::DAY)
        .bind(most)
        // The last copy of a letter goes out within two days of its invitation.
        .bind(now - Duration::days(3))
        .fetch_one(self.connection())
        .await?;
        Ok(sent)
    }

    /// Whether the letter of an invitation can go out once more, when it may have arrived. Nobody else is
    /// invited here until this is saved. What is no invitation's, or is not counted, has no such limit.
    pub(crate) async fn has_room_for_copy(
        mut self,
        letter: JobId,
        letters_a_day: i64,
        now: OffsetDateTime,
    ) -> Result<(Tx<Anywhere>, bool)> {
        self.hold_still().await?;
        let address: Option<String> = sqlx::query_scalar(
            "SELECT address::text FROM invitations
            WHERE organization_id = $1 AND letter_id = $2 AND counted",
        )
        .bind(self.organization())
        .bind(letter.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(address) = address else {
            return Ok((self.anywhere(), true));
        };
        let (all, to_one) = self.letters_sent(&address, now).await?;
        if to_one >= LETTERS_TO_ONE_IN_A_DAY || all >= letters_a_day {
            return Ok((self.anywhere(), false));
        }
        let Some(counts) = self.counts_for().await? else {
            return Ok((self.anywhere(), true));
        };
        let all = all + self.customers_made(now).await?;
        if all >= LETTERS_OF_ONE_OWN_CUSTOMER {
            return Ok((self.anywhere(), false));
        }
        let (tx, next) = self
            .counts_with_all_own(counts.app, counts.is_one_of_few(all), now)
            .await?;
        Ok((tx, next.is_none()))
    }

    /// No other change is made in the organization until this one is saved.
    pub(crate) async fn hold_still(&mut self) -> Result<()> {
        sqlx::query("SELECT FROM organizations WHERE id = $1 FOR NO KEY UPDATE")
            .bind(self.organization())
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Ends one whose link works, or would if whoever invited could still do so. One that is over
    /// already stays as it is.
    pub(crate) async fn end_one(
        &mut self,
        by: Actor,
        was: &Invitation,
        now: OffsetDateTime,
    ) -> Result<()> {
        match was.state {
            InvitationState::Accepted(_) => return Err(InvitationFailure::AcceptedAlready.into()),
            InvitationState::Ended(_) | InvitationState::Expired => return Ok(()),
            InvitationState::Open | InvitationState::Suspended => {}
        }
        let letter: Option<Uuid> = sqlx::query_scalar(
            "UPDATE invitations SET revoked_at = $3 WHERE organization_id = $1 AND id = $2
            RETURNING letter_id",
        )
        .bind(self.organization())
        .bind(was.id.as_uuid())
        .bind(now)
        .fetch_one(self.connection())
        .await?;
        self.send_no_more(letter.map(JobId::from_uuid), now).await?;
        let event = Event::InvitationEnded {
            invitation: was.id,
            address: was.address.clone(),
        };
        self.record(by, &event).await
    }

    /// A letter that waits is not sent any more. One that is being sent goes, with a link that does not
    /// work.
    async fn send_no_more(&mut self, letter: Option<JobId>, now: OffsetDateTime) -> Result<()> {
        let Some(letter) = letter else { return Ok(()) };
        sqlx::query(
            "UPDATE jobs SET done_at = $3, last_error = $4
            WHERE organization_id = $1 AND id = $2 AND done_at IS NULL",
        )
        .bind(self.organization())
        .bind(letter.as_uuid())
        .bind(now)
        .bind(NOT_NEEDED)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// An invitation by its link, with the time that it ends at, unless it was used or ended or whoever
    /// made it may not give this any more. That is judged at this moment, for the page as for
    /// whoever accepts it.
    pub(crate) async fn invited(
        mut self,
        link: &[u8; 32],
    ) -> Result<(Self, Option<(Used, OffsetDateTime)>)> {
        let row = sqlx::query(
            "SELECT i.id, i.address::text, i.name::text, r.key::text AS role, i.by_mail,
                i.letter_id, i.created_at, i.expires_at, i.made_by_membership, i.made_by_agent,
                i.made_with, i.by_app_key
            FROM invitations i
            JOIN roles r ON r.organization_id = i.organization_id AND r.id = i.role_id
            WHERE i.organization_id = $1 AND i.token_hash = $2 AND i.used_at IS NULL
                AND i.revoked_at IS NULL",
        )
        .bind(self.organization())
        .bind(link.as_slice())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else {
            return Ok((self, None));
        };
        let used = Used {
            id: InvitationId::from_uuid(row.try_get("id")?),
            address: row.try_get("address")?,
            name: if_name_in(&row, "name")?,
            role: role_in(&row, "role")?,
            by_mail: row.try_get("by_mail")?,
            letter: row
                .try_get::<Option<Uuid>, _>("letter_id")?
                .map(JobId::from_uuid),
            created_at: row.try_get("created_at")?,
            by_member: row.try_get("made_by_membership")?,
            by_agent: row.try_get("made_by_agent")?,
            by_app_key: row.try_get("by_app_key")?,
        };
        let by = self.stands(MadeBy::of(&row)?).await?;
        let by = by.role_for(used.created_at);
        let found = if still_invites(by, used.role) {
            Some((used, row.try_get("expires_at")?))
        } else {
            None
        };
        Ok((self, found))
    }

    /// What the link says of the app that it brings.
    async fn brought_app(&mut self, link: &[u8]) -> Result<Option<(AppId, BroughtApp)>> {
        type Row = (Uuid, String, Option<String>, Option<Called>, bool);
        let row: Option<Row> = sqlx::query_as(
            "SELECT a.id, a.title::text, o.owner_title::text, r.title::text, a.disabled_at IS NULL
            FROM invitations i
            JOIN app_organizations o ON o.app_id = i.gives_app
                AND o.served_organization_id = i.organization_id
            JOIN apps a ON a.id = o.app_id
            LEFT JOIN roles r ON r.app_id = i.gives_app AND r.id = i.gives_role
            WHERE i.organization_id = $1 AND i.token_hash = $2",
        )
        .bind(self.organization())
        .bind(link)
        .fetch_optional(self.connection())
        .await?;
        Ok(row.and_then(|(app, title, owner, role, is_on)| {
            let to = BroughtApp {
                of: InvitedTo {
                    title,
                    owner_title: owner?,
                },
                role: role.map(|Called(role)| role),
                is_on,
            };
            Some((AppId::from_uuid(app), to))
        }))
    }

    /// The titles of the other apps that are open to the groups of an invitation now, which whoever joins by it is in.
    async fn opens_by_groups(&mut self, link: &[u8]) -> Result<Vec<String>> {
        let titles: Vec<Called> = sqlx::query_scalar(
            "SELECT a.title::text FROM apps a
            WHERE a.disabled_at IS NULL AND a.id IN (
                SELECT x.app_id FROM invitations i
                JOIN invitation_groups g ON g.organization_id = i.organization_id
                    AND g.invitation_id = i.id
                JOIN access x ON x.organization_id = g.organization_id AND x.group_id = g.group_id
                WHERE i.organization_id = $1 AND i.token_hash = $2
                    AND x.app_id IS DISTINCT FROM i.gives_app)
            ORDER BY lower(a.title), a.id",
        )
        .bind(self.organization())
        .bind(link)
        .fetch_all(self.connection())
        .await?;
        Ok(titles.into_iter().map(|Called(title)| title).collect())
    }

    /// What somebody is told of it before they accept.
    pub(crate) async fn invited_there(&mut self, used: &Used) -> Result<InvitedThere> {
        let by = match used.by_member {
            _ if used.by_app_key => WhoInvited::App,
            None => WhoInvited::Unsaid,
            Some(member) => {
                let name =
                    "SELECT name::text FROM memberships WHERE organization_id = $1 AND id = $2";
                let name = sqlx::query(name).bind(self.organization()).bind(member);
                let name = name.fetch_one(self.connection()).await?;
                WhoInvited::Person(name_in(&name, "name")?)
            }
        };
        Ok(InvitedThere {
            role: used.role,
            name: used.name.clone(),
            by,
        })
    }

    /// The one that is open for this address, judged in the same way. Only for whoever has shown that it is theirs.
    pub(crate) async fn invited_at(
        mut self,
        address: &str,
        brings: Option<AppId>,
        now: OffsetDateTime,
    ) -> Result<(Self, Option<Used>)> {
        let link: Option<[u8; 32]> = sqlx::query_scalar(
            "SELECT token_hash::bytea FROM invitations WHERE organization_id = $1
                AND address_key = lower($2 COLLATE \"C\")
                AND used_at IS NULL AND revoked_at IS NULL AND expires_at > $3
                AND ($4::uuid IS NULL OR gives_app = $4)
            ORDER BY id DESC LIMIT 1",
        )
        .bind(self.organization())
        .bind(address)
        .bind(now)
        .bind(brings.map(AppId::as_uuid))
        .fetch_optional(self.connection())
        .await?;
        let Some(link) = link else {
            return Ok((self, None));
        };
        let (tx, found) = self.invited(&link).await?;
        Ok((tx, found.map(|(used, _)| used)))
    }

    /// The same for whoever is about to accept it. No other change is made in the organization until
    /// this one is saved, so of two who accept at once one finds it used, and a role that was
    /// taken from whoever invited is seen.
    async fn invitation_to_use(
        mut self,
        link: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<(Self, Option<Used>)> {
        self.hold().await?;
        let (tx, found) = self.invited(link).await?;
        let found = found.filter(|(_, expires_at)| now < *expires_at);
        Ok((tx, found.map(|(used, _)| used)))
    }

    /// Whether it takes in somebody who was never here. Not where its address is, or was here once, that of somebody who
    /// was ended here, wherever else they belong, and it does not bring them back ([`Used::brings_back`]).
    /// Nor does an app's key where somebody here has the address. Each way to join by a link asks this.
    pub(crate) async fn takes_in_new(self, used: &Used) -> Result<(Self, bool)> {
        let here = OrganizationId::from_uuid(self.organization());
        let mut finding = self.enter(System::FindPerson).await?;
        let whose = finding.person_at(&used.address).await?;
        let mut tx = finding.in_organization(here).await?;
        let place = match whose {
            Some(person) => tx.place_of(person).await?,
            None => None,
        };
        let (somebody_has_it, left) = tx.had_here(&used.address).await?;
        let is_theirs = matches!(place, Some((_, None)));
        if used.by_app_key && somebody_has_it && !is_theirs {
            return Ok((tx, false));
        }
        let left = left.max(place.and_then(|(_, ended_at)| ended_at));
        let takes = left.is_none_or(|left| used.brings_back(left));
        Ok((tx, takes))
    }

    /// Whether somebody who belongs here has this address, and when the last of those was ended who had it, at the end or
    /// before. Each way in for somebody new asks this: by a link, by signing up, and by an account at another server.
    pub(crate) async fn had_here(
        &mut self,
        address: &str,
    ) -> Result<(bool, Option<OffsetDateTime>)> {
        // Two questions, so that the first one is asked of an index. The end is by the clock here, as an invitation is.
        let had = sqlx::query_as(
            "SELECT coalesce(bool_or(has_it AND ended_at IS NULL), false),
                max(coalesce(last_ended_at, ended_at)) FILTER (WHERE ended_at IS NOT NULL)
            FROM (SELECT ended_at, last_ended_at, true AS has_it FROM memberships
                    WHERE organization_id = $1 AND address_key = lower($2 COLLATE \"C\")
                UNION ALL SELECT ended_at, last_ended_at, false FROM memberships
                    WHERE organization_id = $1 AND earlier_addresses IS NOT NULL
                        AND lower($2 COLLATE \"C\") = ANY (earlier_addresses)) AS had",
        )
        .bind(self.organization())
        .bind(address);
        Ok(had.fetch_one(self.connection()).await?)
    }

    /// Whether somebody who was ended here had this address, and this invitation, if there is one, is not from since.
    pub(crate) async fn had_before(
        &mut self,
        address: &str,
        invited: Option<&Used>,
    ) -> Result<bool> {
        let (_, left) = self.had_here(address).await?;
        Ok(left.is_some_and(|left| !invited.is_some_and(|used| used.brings_back(left))))
    }

    /// The open invitations to whatever leads to the mailbox of a member, by the address that they have here or one that
    /// they had: what stands behind a `+` makes nobody else of them.
    pub(crate) async fn open_to_the_mailbox_of(
        &mut self,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> Result<Vec<InvitationId>> {
        let theirs: Vec<String> = sqlx::query_scalar(
            "SELECT unnest(earlier_addresses || address_key) FROM memberships
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let theirs: BTreeSet<_> = theirs.iter().map(|one| mailbox(one)).collect();
        // There are never many: `OPEN_INVITATIONS` at most.
        let open: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, address::text FROM invitations
            WHERE organization_id = $1 AND used_at IS NULL AND revoked_at IS NULL AND expires_at > $2",
        )
        .bind(self.organization())
        .bind(now)
        .fetch_all(self.connection())
        .await?;
        let to_them = open
            .into_iter()
            .filter(|(_, to)| theirs.contains(&mailbox(to)));
        Ok(to_them.map(|(id, _)| InvitationId::from_uuid(id)).collect())
    }

    /// The app that whoever invites names, which they can then open once they join. Naming it gives it, so it takes
    /// what giving an app takes. Only the app that this organization is a customer of can be named: of no other
    /// does the invitation's page say who sees them there.
    async fn app_to_bring(&mut self, own: Role, app: &Ref<AppId>) -> Result<AppId> {
        if !own.may(Permission::ManageAccess) {
            return Err(NotAllowed::Permission.into());
        }
        let app = self.app_here(app).await?.name.id;
        if self.app_of_customer().await? != Some(app) {
            return Err(InvitationFailure::NotCustomersApp.into());
        }
        Ok(app)
    }

    /// The app that this organization was made for, while it is still open to it.
    pub(crate) async fn app_of_customer(&mut self) -> Result<Option<AppId>> {
        let app: Option<Uuid> = sqlx::query_scalar(
            "SELECT o.customer_of_app FROM organizations o, app_organizations opening
            WHERE o.id = $1 AND opening.app_id = o.customer_of_app
                AND opening.served_organization_id = o.id",
        )
        .bind(self.organization())
        .fetch_optional(self.connection())
        .await?;
        Ok(app.map(AppId::from_uuid))
    }

    async fn with_app(&mut self, id: InvitationId) -> Result<Option<WithApp>> {
        let row: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
            "SELECT gives_app, gives_role FROM invitations WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(row.and_then(|(app, role)| {
            Some(WithApp {
                app: AppId::from_uuid(app?),
                role: role.map(RoleId::from_uuid),
            })
        }))
    }

    /// Gives a member who has just joined what the invitation promised, and uses it up. Says which app it
    /// brought, so that whoever gives that app too leaves it at once.
    pub(crate) async fn use_up(
        &mut self,
        used: &Used,
        member: Named<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<Option<AppId>> {
        // Read as it is used up: whoever closes the app at this moment takes it off the row first, or waits.
        let done: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
            "UPDATE invitations SET used_at = $3
            WHERE organization_id = $1 AND id = $2 AND used_at IS NULL AND revoked_at IS NULL
            RETURNING gives_app, gives_role",
        )
        .bind(self.organization())
        .bind(used.id.as_uuid())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        // The lock on the organization keeps this from happening.
        let Some((app, app_role)) = done else {
            return Err(Error::Unavailable);
        };
        // Everyone is a member without a row that says so.
        if used.role != Role::Member {
            sqlx::query(
                "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT organization_id, $2, id FROM roles
                WHERE organization_id = $1 AND app_id IS NULL AND key = $3",
            )
            .bind(self.organization())
            .bind(member.id.as_uuid())
            .bind(used.role.as_str())
            .execute(self.connection())
            .await?;
        }
        sqlx::query(
            "INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT organization_id, group_id, $3 FROM invitation_groups
            WHERE organization_id = $1 AND invitation_id = $2",
        )
        .bind(self.organization())
        .bind(used.id.as_uuid())
        .bind(member.id.as_uuid())
        .execute(self.connection())
        .await?;
        self.send_no_more(used.letter, now).await?;
        if used.role.may(Permission::ManageAccess) {
            Box::pin(self.tell_new_admin(member.id)).await?;
        }
        let actor = Actor::Person(member.id);
        let event = Event::InvitationAccepted {
            invitation: used.id,
            member: member.clone(),
        };
        self.record(actor, &event).await?;
        let Some(app) = app.map(AppId::from_uuid) else {
            return Ok(None);
        };
        self.give_with_invitation(app, app_role, member, None)
            .await?;
        Ok(Some(app))
    }

    /// Gives a member the app, unless they have it by their own name with this role already. `by_app` is the app
    /// whose key does it.
    pub(crate) async fn give_with_invitation(
        &mut self,
        app: AppId,
        role: Option<Uuid>,
        member: Named<MembershipId>,
        by_app: Option<Mention<AppId>>,
    ) -> Result<()> {
        let given = sqlx::query(
            "INSERT INTO access (organization_id, id, app_id, membership_id, role_id)
            VALUES ($1, $2, $3, $4, $5) ON CONFLICT ON CONSTRAINT access_once_key DO NOTHING",
        )
        .bind(self.organization())
        .bind(AccessId::new().as_uuid())
        .bind(app.as_uuid())
        .bind(member.id.as_uuid())
        .bind(role)
        .execute(self.connection())
        .await?;
        if given.rows_affected() == 0 {
            return Ok(());
        }
        let row = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text,
                (SELECT r.key::text FROM roles r WHERE r.app_id = a.id AND r.id = $2) AS role
            FROM apps a WHERE a.id = $1",
        )
        .bind(app.as_uuid())
        .bind(role)
        .fetch_one(self.connection())
        .await?;
        let event = Event::AccessGiven {
            app: mention(&row, ["id", "name", "title"], AppId::from_uuid)?,
            to: GivenTo::Person(member),
            role: row.try_get("role")?,
            by_app,
        };
        self.record(Actor::System, &event).await
    }

    /// Makes somebody new, who belongs here from then on. None when somebody signs in already with the address
    /// that they have shown.
    pub(crate) async fn new_person(
        self,
        new: &Brings<'_>,
        now: OffsetDateTime,
    ) -> Result<(Self, Option<Named<MembershipId>>)> {
        let here = OrganizationId::from_uuid(self.organization());
        let mut finding = self.enter(System::FindPerson).await?;
        if new.has_shown_address {
            let is_free;
            (finding, is_free) = finding.let_go(new.address, now).await?;
            if !is_free {
                return Ok((finding.in_organization(here).await?, None));
            }
        }
        let mut tx = finding.joining(here, new.person).await?;
        let verified_at = new.has_shown_address.then_some(now);
        let made = tx.join_as_new_person(new.name, new.address, true, verified_at, now);
        let id = made.await?;
        tx.set_name_parts(id, new.parts).await?;
        let mut tx = tx.as_person(new.person).await?;
        match new.means {
            Some(NewMeans::Passkey(passkey)) => tx.add_own_passkey(passkey, now).await?,
            Some(NewMeans::Password(hash)) => tx.set_password(hash, now).await?,
            None => {}
        }
        let name = new.name.to_owned();
        let tx = tx.in_organization(here).await?;
        Ok((tx, Some(Named { id, name })))
    }

    /// Has somebody who was ended here belong here again, by an account that is all they have. As with
    /// [`Self::settle`], whoever else is signed in as them is out.
    pub(crate) async fn comes_back(
        self,
        person: PersonId,
        place: MembershipId,
        used: &Used,
        parts: NameParts,
        now: OffsetDateTime,
    ) -> Result<(Self, MeansVersion)> {
        let here = OrganizationId::from_uuid(self.organization());
        let mut own = self.as_person(person).await?;
        if own.end_other_sessions(None, now).await? {
            own.record(None, None, &Event::SignedOutElsewhere).await?;
        }
        own.gives(&used.address).await?;
        let version = own.means_version().await?;
        let name = match &used.name {
            Some(name) => name.clone(),
            None => own.name().await?,
        };
        let mut joining = own.joining(here, person).await?;
        joining.begin_again(place, &name, used).await?;
        joining.set_name_parts(place, &parts).await?;
        let mut tx = joining.in_organization(here).await?;
        tx.use_up(used, Named { id: place, name }, now).await?;
        Ok((tx, version))
    }

    /// Before somebody who signs in here already belongs to this organization too: what they do not say is theirs
    /// stops working, and whoever else is signed in as them is out. Otherwise says why they stay out, and has
    /// changed nothing.
    pub(crate) async fn settle(
        self,
        settles: &Settles<'_>,
        address: &str,
        now: OffsetDateTime,
    ) -> Result<(Tx<AsPerson>, Option<Accepted>)> {
        let Settles { by, keeps, passkey } = settles;
        let here = OrganizationId::from_uuid(self.organization());
        let person = by.person();
        let mut own = self.as_person(person).await?;
        // Whoever vouches for an address at this moment is done before, or sees that they belong here.
        // Nor is a way in of theirs removed until this is done.
        hold(person).fetch_optional(own.connection()).await?;
        let tx = own.in_organization(here).await?;
        let (tx, joins) = tx.joins_with(person, Some(by), address).await?;
        let mut own = tx.as_person(person).await?;
        if joins.is_unseen(keeps) {
            return Ok((own, Some(Accepted::Unseen)));
        }
        let needs_passkey = joins.needs_passkey(keeps);
        if needs_passkey && passkey.is_none() {
            return Ok((own, Some(Accepted::NeedsPasskey)));
        }
        // Whoever else has it would get into this organization too. So would whoever is signed in as
        // them, and what they got in with can be gone by now.
        let lost = joins.lost(keeps);
        if own.end_other_sessions(Some(by.session()), now).await? {
            own.record(None, None, &Event::SignedOutElsewhere).await?;
        }
        let mut own = own.lose(&lost, by.session(), now).await?;
        if let Some(passkey) = passkey.filter(|_| needs_passkey) {
            own.add_own_passkey(passkey, now).await?;
        }
        own.gives(address).await?;
        for one in &lost {
            if let Opens::Address { address, .. } = one {
                own.record_given_up(address).await?;
            }
        }
        Ok((own, None))
    }

    /// Someone's place here, and when they left it, if they did.
    pub(crate) async fn place_of(
        &mut self,
        person: PersonId,
    ) -> Result<Option<(MembershipId, Option<OffsetDateTime>)>> {
        let row: Option<(Uuid, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT id, CASE WHEN ended_at IS NOT NULL THEN coalesce(last_ended_at, ended_at) END
            FROM memberships WHERE organization_id = $1 AND person_id = $2",
        )
        .bind(self.organization())
        .bind(person.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(row.map(|(id, ended_at)| (MembershipId::from_uuid(id), ended_at)))
    }

    /// What joining here with this address does to somebody. What they showed when `by` was judged is not
    /// asked about.
    pub(crate) async fn joins_with(
        mut self,
        person: PersonId,
        by: Option<&FullySignedIn>,
        address: &str,
    ) -> Result<(Self, ToJoin)> {
        let organization = OrganizationId::from_uuid(self.organization());
        let rules = self.rules(None).await?.rules;
        let mut own = self.as_person(person).await?;
        let joins = own.joins_by(rules, by, address).await?;
        Ok((own.in_organization(organization).await?, joins))
    }
}

impl Tx<AsPerson> {
    /// What it does to them to belong to one more organization, which has these rules.
    pub(crate) async fn joins_by(
        &mut self,
        rules: Rules,
        by: Option<&FullySignedIn>,
        address: &str,
    ) -> Result<ToJoin> {
        let shown = match by {
            Some(by) => self.just_shown(by).await?,
            None => Vec::new(),
        };
        let ways = self.ways_in().await?;
        let mut addresses = ways.addresses.iter();
        Ok(ToJoin {
            is_theirs: addresses.any(|(_, one)| one.eq_ignore_ascii_case(address)),
            opens: ways.besides(&shown, address),
            has: self.has().await?,
            rules,
            belongs_to: self.belongs_to().await?,
            signed_in_elsewhere: match by {
                Some(by) => self.signed_in_elsewhere(by.session()).await?,
                None => false,
            },
            used_passkey: shown.iter().any(|proof| proof.passkey.is_some()),
        })
    }
}

impl Tx<InOrganization> {
    /// Changes somebody's first and last name and nothing else of them, as a file does. It is refused and
    /// written down as a change of their name is.
    pub(crate) async fn change_name_parts(
        &mut self,
        own: &Judged,
        by: &Acting,
        id: MembershipId,
        change: &MemberChange,
    ) -> Result<()> {
        self.person_now(id).await?;
        let was = self.person_here(id).await?;
        if !own.reaches(highest(&was.roles)) {
            return Err(NotAllowed::AboveOwnRole.into());
        }
        let (becomes, changes) = was.changed(change);
        if changes.is_empty() {
            return Ok(());
        }
        let (person, agent) = match by.actor() {
            Actor::Person(id) => (Some(id.as_uuid()), None),
            Actor::Agent(id) => (None, Some(id.as_uuid())),
            Actor::Operator | Actor::System => (None, None),
        };
        // It can be their own, as in a change of their name.
        self.confirm_before_ends().await?;
        sqlx::query(
            "UPDATE memberships SET given_name = $3, family_name = $4, version = version + 1,
                changed_at = clock_timestamp(), changed_by_membership = $5, changed_by_agent = $6
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(&becomes.given_name)
        .bind(&becomes.family_name)
        .bind(person)
        .bind(agent)
        .execute(self.connection())
        .await?;
        let member = Named {
            id,
            name: becomes.name,
        };
        let event = Event::MemberChanged { member, changes };
        self.record(by.actor(), &event).await
    }
}

fn failed_letter(row: &PgRow) -> Result<FailedLetter> {
    let given_up_at: Option<OffsetDateTime> = row.try_get("letter_done_at")?;
    let next_at: Option<OffsetDateTime> = row.try_get("letter_next_at")?;
    Ok(FailedLetter {
        id: JobId::from_uuid(row.try_get("letter_id")?),
        invitation: InvitationId::from_uuid(row.try_get("id")?),
        address: row.try_get("address")?,
        name: if_name_in(row, "name")?,
        written_at: row.try_get("letter_created_at")?,
        sending: sending(row)?,
        again_at: next_at.filter(|_| given_up_at.is_none()),
        given_up_at,
    })
}

fn app_given(row: &PgRow) -> Result<Option<Mention<AppId>>> {
    let Some(id) = row.try_get::<Option<Uuid>, _>("app_id")? else {
        return Ok(None);
    };
    Ok(Some(Mention {
        id: AppId::from_uuid(id),
        name: row.try_get("app_name")?,
        title: row.try_get("app_title")?,
    }))
}

fn read(row: &PgRow) -> Result<Invitation> {
    let Json(groups): Json<Vec<(Uuid, String, Called)>> = row.try_get("groups")?;
    let group = |(id, name, Called(title))| Mention {
        id: GroupId::from_uuid(id),
        name,
        title,
    };
    let used_at: Option<OffsetDateTime> = row.try_get("used_at")?;
    let ended_at: Option<OffsetDateTime> = row.try_get("revoked_at")?;
    let state = match (used_at, ended_at) {
        (Some(at), _) => InvitationState::Accepted(at),
        (None, Some(at)) => InvitationState::Ended(at),
        // Until it is judged.
        (None, None) => InvitationState::Open,
    };
    Ok(Invitation {
        id: InvitationId::from_uuid(row.try_get("id")?),
        address: row.try_get("address")?,
        name: if_name_in(row, "name")?,
        role: role_in(row, "role")?,
        groups: groups.into_iter().map(group).collect(),
        app: app_given(row)?,
        made_by: made_by(row)?,
        is_by_app: row.try_get("by_app_key")?,
        created_at: row.try_get("created_at")?,
        expires_at: row.try_get("expires_at")?,
        state,
        sending: sending(row)?,
    })
}

/// Who has shown that an address is theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holder {
    Nobody,
    /// Somebody who belongs to an organization, or whom whoever runs the machine disabled.
    Stays,
    /// Somebody who belongs nowhere any more.
    Left(PersonId),
}

impl Tx<System> {
    /// Only in [`System::FindPerson`], and only whoever has shown that the address is theirs may be told.
    pub(crate) async fn holder(mut self, address: &str) -> Result<(Self, Holder)> {
        let Some(person) = self.person_at(address).await? else {
            return Ok((self, Holder::Nobody));
        };
        let mut own = self.as_person(person).await?;
        let stays: bool = sqlx::query_scalar(
            "SELECT p.disabled_at IS NOT NULL OR EXISTS (SELECT FROM memberships m
                WHERE m.person_id = p.id AND m.ended_at IS NULL) FROM people p WHERE p.id = $1",
        )
        .bind(own.person())
        .fetch_one(own.connection())
        .await?;
        let holder = if stays {
            Holder::Stays
        } else {
            Holder::Left(person)
        };
        Ok((own.enter(System::FindPerson).await?, holder))
    }

    /// Frees an address for whoever has just shown that it is theirs. Somebody who belongs nowhere any more
    /// loses it: who reads the mail there now need not be who they were. False when it is not free.
    pub(crate) async fn let_go(self, address: &str, now: OffsetDateTime) -> Result<(Self, bool)> {
        let (tx, holder) = self.holder(address).await?;
        let Holder::Left(person) = holder else {
            return Ok((tx, holder == Holder::Nobody));
        };
        let mut own = tx.as_person(person).await?;
        hold(person).fetch_optional(own.connection()).await?;
        // They can have joined somewhere until then, or somebody else has taken it over.
        let tx = own.enter(System::FindPerson).await?;
        let (tx, holder) = tx.holder(address).await?;
        if holder != Holder::Left(person) {
            return Ok((tx, holder == Holder::Nobody));
        }
        let own = tx.as_person(person).await?;
        let own = own.take_back(address, None, now).await?;
        Ok((own.enter(System::FindPerson).await?, true))
    }
}

impl Tx<AsPerson> {
    async fn add_own_passkey(&mut self, passkey: &NewPasskey, now: OffsetDateTime) -> Result<()> {
        let domain: String = sqlx::query_scalar("SELECT passkey_domain FROM issuers")
            .fetch_one(self.connection())
            .await?;
        self.add_passkey(&domain, passkey, now).await
    }

    /// Notes an address as one that they gave themselves. That says nothing of whose it is.
    pub(crate) async fn gives(&mut self, address: &str) -> Result<()> {
        self.has_address(address, true).await
    }

    /// Notes an address as one that they can show to be theirs. `given` when they gave it themselves.
    pub(crate) async fn has_address(&mut self, address: &str, given: bool) -> Result<()> {
        sqlx::query(
            "WITH known AS (UPDATE person_emails SET given = given OR $4,
                    given_up_at = CASE WHEN $4 THEN NULL ELSE given_up_at END
                WHERE person_id = $2 AND address_key = lower($3 COLLATE \"C\") RETURNING id)
            INSERT INTO person_emails (id, person_id, address, given) SELECT $1, $2, $3, $4
            WHERE NOT EXISTS (SELECT FROM known)",
        )
        .bind(Uuid::now_v7())
        .bind(self.person())
        .bind(address)
        .bind(given)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// They say that it is not theirs after all. Whoever runs the machine is told so before their word makes
    /// it count again.
    pub(crate) async fn gives_no_more(&mut self, address: &str, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE person_emails SET given = false, given_up_at = $3 WHERE person_id = $1
                AND address_key = lower($2 COLLATE \"C\")",
        )
        .bind(self.person())
        .bind(address)
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// What they showed in the sign-in that this was judged by, and not what is older in the same session.
    async fn just_shown(&mut self, by: &FullySignedIn) -> Result<Vec<ProofRow>> {
        let session = self.session_row(by.session()).await?;
        let proofs = session.map(|session| session.proofs).unwrap_or_default();
        let is_of_it = |proof: &ProofRow| proof.at >= by.auth_time();
        Ok(proofs.into_iter().filter(is_of_it).collect())
    }

    /// Has an address not count as theirs any more. Whatever takes that away does it here, behind
    /// [`hold`]: it was a way in, by a code or a link that goes there. So whoever is in or halfway in is
    /// out, but for the session `but`, and no code that is on its way there works.
    pub(crate) async fn take_back(
        mut self,
        address: &str,
        but: Option<SessionId>,
        now: OffsetDateTime,
    ) -> Result<Self> {
        sqlx::query(
            "UPDATE person_emails SET verified_at = NULL WHERE person_id = $1
                AND address_key = lower($2 COLLATE \"C\")",
        )
        .bind(self.person())
        .bind(address)
        .execute(self.connection())
        .await?;
        self.end_other_sessions(but, now).await?;
        let person = PersonId::from_uuid(self.person());
        let mut tx = self.enter(System::SignIn).await?;
        // Not those by which somebody else shows that it is theirs, or has shown it to sign up as somebody new.
        sqlx::query(
            "UPDATE email_codes SET used_at = $3 WHERE used_at IS NULL AND shown_until IS NULL
                AND address_key = lower($1 COLLATE \"C\")
                AND (person_id IS NULL OR person_id = $2)",
        )
        .bind(address)
        .bind(person.as_uuid())
        .bind(now)
        .execute(tx.connection())
        .await?;
        tx.as_person(person).await
    }

    /// Writes down that they said that an address is not theirs: for themselves, and in each organization that
    /// shows it of them and to which they had said that it is theirs. Any other would only learn from it which
    /// address they had.
    async fn record_given_up(&mut self, address: &str) -> Result<()> {
        let event = Event::AddressGivenUp {
            address: address.to_owned(),
        };
        self.record(None, None, &event).await?;
        let shown_by: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT organization_id, id FROM memberships WHERE person_id = $1 AND ended_at IS NULL
                AND address_said AND address_key = lower($2 COLLATE \"C\") ORDER BY organization_id",
        )
        .bind(self.person())
        .bind(address)
        .fetch_all(self.connection())
        .await?;
        for (organization, membership) in shown_by {
            let place = Place {
                organization: OrganizationId::from_uuid(organization),
                membership: MembershipId::from_uuid(membership),
            };
            self.record(Some(place), None, &event).await?;
        }
        Ok(())
    }

    async fn name(&mut self) -> Result<String> {
        let name = sqlx::query_scalar("SELECT name::text FROM people WHERE id = $1");
        let name = name.bind(self.person());
        let Called(name) = name.fetch_one(self.connection()).await?;
        Ok(name)
    }
}

impl Tx<Joining> {
    /// Makes the membership of somebody who was never here. `said` is that the address is theirs, as whoever
    /// joins with it says, so it is only for what the person does themselves.
    pub(crate) async fn join_as(
        &mut self,
        name: &str,
        address: &str,
        said: bool,
    ) -> Result<MembershipId> {
        let (organization, person) = self.both();
        let id = MembershipId::new();
        sqlx::query(
            "INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id.as_uuid())
        .bind(organization)
        .bind(person)
        .bind(name)
        .bind(address)
        .bind(said)
        .execute(self.connection())
        .await?;
        Ok(id)
    }

    /// What they said their first and last name are, or that they said neither.
    pub(crate) async fn set_name_parts(
        &mut self,
        id: MembershipId,
        parts: &NameParts,
    ) -> Result<()> {
        let (organization, person) = self.both();
        sqlx::query(
            "UPDATE memberships SET given_name = $4, family_name = $5
            WHERE organization_id = $1 AND person_id = $2 AND id = $3",
        )
        .bind(organization)
        .bind(person)
        .bind(id.as_uuid())
        .bind(&parts.given_name)
        .bind(&parts.family_name)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Begins one that has ended again. The database emptied it when it ended, so nothing is given back
    /// here, nor what another system knew them by. The apps know them by the same id as before. Whoever
    /// invited them wrote the address that they are shown with now, and they say by joining that it is theirs.
    async fn begin_again(&mut self, id: MembershipId, name: &str, used: &Used) -> Result<()> {
        let (organization, person) = self.both();
        sqlx::query(
            "UPDATE memberships SET ended_at = NULL, external_id = NULL, name = $4, address = $5,
                address_said = true,
                version = version + 1, back_since = clock.now, changed_at = clock.now,
                changed_by_membership = $6, changed_by_agent = $7
            FROM (SELECT clock_timestamp() AS now OFFSET 0) clock
            WHERE organization_id = $1 AND person_id = $2 AND id = $3",
        )
        .bind(organization)
        .bind(person)
        .bind(id.as_uuid())
        .bind(name)
        .bind(&used.address)
        .bind(used.by_member)
        .bind(used.by_agent)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    use hallkeep_core::{Sessions, SignedInBy, decide_fully_signed_in};

    let (store, by, side) = (walk.store, walk.by, walk.side);
    let now = OffsetDateTime::now_utc();
    let new = tests::new("new@example.com", [1; 32]);
    let done = store.invite(by, &new, None, now).await;
    let stands_no_more = matches!(done, Err(Error::NotAllowed(_)));
    walk.did("invite_to", done).await;
    let first = "SELECT id FROM invitations WHERE organization_id = ";
    let first = format!("{first}'{}' ORDER BY id LIMIT 1", side.organization);
    let first = walk.fixture.database.value(first).await;
    let first = InvitationId::from_uuid(first.parse().unwrap());
    let link = tests::by_hand([2; 32]);
    let done = store.invite_again(by, first, &link, now).await;
    let second = done.as_ref().map_or(first, |one| one.id);
    walk.did("invite_again", done).await;
    let done = store.end_invitation(by, second, now).await;
    walk.did("end_invitation", done).await;
    let change = MemberChange {
        name: Some("Other".to_owned()),
        ..MemberChange::default()
    };
    let member = side.member.membership;
    let done = store.change_person(by, member, None, &change).await;
    walk.did("change_person", done).await;

    // Whoever joins stands on the link, or on a session of their own, so here that is what has ended.
    let ended = if stands_no_more { "now()" } else { "NULL" };
    let someone = walk.fixture.b.member.person;
    let random = || {
        let half = || *Uuid::now_v7().as_bytes();
        let both: Vec<u8> = [half(), half()].concat();
        <[u8; 32]>::try_from(both).unwrap()
    };
    let start = store.start_session(someone, SignedInBy::Passkey, random(), now);
    let session = start.await.unwrap().unwrap();
    let full = decide_fully_signed_in(store, someone, session, now).await;
    let full = full.unwrap().unwrap();
    let (new_link, own_link) = (random(), random());
    let invited = |link: [u8; 32], revoked_at: &str| {
        let hex: String = link.iter().map(|byte| format!("{byte:02x}")).collect();
        format!(
            "INSERT INTO invitations (id, organization_id, address, role_id, token_hash,
                expires_at, revoked_at)
            VALUES (gen_random_uuid(), '{}', '{hex}@example.com', '{}', decode('{hex}', 'hex'),
                now() + interval '1 day', {revoked_at});",
            side.organization, side.roles.member
        )
    };
    let sql = invited(new_link, ended)
        + &invited(own_link, "NULL")
        + &format!(
            "UPDATE sessions SET revoked_at = {ended} WHERE id = '{}'",
            session.as_uuid()
        );
    walk.prepare(sql).await;
    let keeps = tests::everything(store, own_link, &full).await;
    let accepted = |done: Result<Accepted>| match done {
        Ok(Accepted::Joined) => Ok(()),
        Ok(Accepted::LinkOver | Accepted::SignedOut) => {
            Err(Error::NotAllowed(NotAllowed::Permission))
        }
        Ok(other) => panic!("{other:?}"),
        Err(error) => Err(error),
    };
    let done = store.join_as_new(new_link, &tests::person(), now).await;
    walk.did("join_as_new", accepted(done)).await;
    let none = NameParts::default();
    let done = store.join(own_link, &full, &keeps, None, &none, now).await;
    walk.did("join", accepted(done)).await;

    let done = hallkeep_core::Departures::end_membership(store, by, member, now).await;
    walk.did("end_membership", done).await;
}

#[cfg(test)]
pub(crate) mod tests {
    use hallkeep_core::{
        Changed, CodeFor, Decision, Doing, Job, Jobs, JustShown, LETTERS_IN_A_DAY, Letter,
        MailedCode, Mailing, Management, MeansChange, MeansVersion, Met, NewJob, NewKey,
        Organizations, Proven, SecondStep, Sessions, SignInRefusal, SignIns, SignedInBy, Whose,
        Work, decide_access, decide_fully_signed_in, decide_inside, decide_key,
    };
    use hallkeep_core::{Departures, Means};
    use sqlx::{AssertSqlSafe, Executor};
    use std::sync::Arc;

    use tokio::task::JoinSet;

    use super::*;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Member as Person, Side, open, until, within_a_minute};
    use crate::{NewOrganization, Vouched};

    const WITH_LOGIN: &str = "UPDATE mail_settings SET login = 'hallkeep', password = 'sealed'";
    const WITHOUT_LOGIN: &str = "UPDATE mail_settings SET login = NULL, password = NULL";

    pub fn by_hand(hash: [u8; 32]) -> NewLink {
        NewLink {
            hash,
            letter: None,
            handed: false,
        }
    }

    fn by_mail(hash: [u8; 32], organization: OrganizationId, through: MailRoute) -> NewLink {
        let id = JobId::new();
        let work = match through {
            MailRoute::Installation => Work::SendMail,
            MailRoute::Organization => Work::SendOwnMail,
        };
        let job = NewJob {
            id,
            whose: Whose::Organization(organization),
            app: None,
            key: id.to_string(),
            work,
            sealed: Some(vec![1]),
        };
        let letter = Some(Letter { job, through });
        NewLink {
            hash,
            letter,
            handed: false,
        }
    }

    pub fn new(address: &str, hash: [u8; 32]) -> NewInvitation {
        NewInvitation {
            address: address.to_owned(),
            name: None,
            role: Role::Member,
            groups: Vec::new(),
            link: by_hand(hash),
        }
    }

    pub fn person() -> NewPerson {
        let id = PersonId::new();
        NewPerson {
            id,
            name: "Robin Vega".to_owned(),
            parts: NameParts::default(),
            means: NewMeans::Passkey(passkey(id.as_uuid())),
        }
    }

    /// What someone who joins is asked about.
    async fn asked(store: &Store, link: [u8; 32], by: &FullySignedIn) -> ToJoin {
        let invited = store.invited(link, now()).await.unwrap().unwrap();
        let invited_as = store.invited_as(&invited, by.person(), Some(by)).await;
        match invited_as.unwrap() {
            InvitedAs::CanJoin(joins) => joins,
            InvitedAs::MemberAlready => panic!("they belong there"),
        }
    }

    /// They have seen all of it, and say that this is theirs.
    fn ticks(joins: &ToJoin, is_theirs: impl Fn(&Opens) -> bool) -> Keeps {
        let theirs = joins.opens.iter().filter(|one| is_theirs(one));
        Keeps {
            shown: joins.opens.iter().map(Opens::key).collect(),
            mine: theirs.map(Opens::key).collect(),
        }
    }

    /// The addresses that they are asked about.
    fn addresses(joins: &ToJoin) -> Vec<&str> {
        let opens = joins.opens.iter();
        let addresses = opens.filter_map(|one| match one {
            Opens::Address { address, .. } => Some(address.as_str()),
            _ => None,
        });
        addresses.collect()
    }

    /// What someone keeps who says that all of it is theirs.
    pub async fn everything(store: &Store, link: [u8; 32], by: &FullySignedIn) -> Keeps {
        let Some(invited) = store.invited(link, now()).await.unwrap() else {
            return Keeps::default();
        };
        let invited_as = store.invited_as(&invited, by.person(), Some(by)).await;
        match invited_as.unwrap() {
            InvitedAs::MemberAlready => Keeps::default(),
            InvitedAs::CanJoin(joins) => ticks(&joins, |_| true),
        }
    }

    /// Joins and keeps all that is theirs.
    pub(crate) async fn joins(
        store: &Store,
        link: [u8; 32],
        by: &FullySignedIn,
        passkey: Option<&NewPasskey>,
    ) -> Result<Accepted> {
        let keeps = everything(store, link, by).await;
        let none = NameParts::default();
        store.join(link, by, &keeps, passkey, &none, now()).await
    }

    fn passkey(id: Uuid) -> NewPasskey {
        NewPasskey {
            credential_id: id.as_bytes().to_vec(),
            credential: r#"{"counter": 1}"#.to_owned(),
            name: "First passkey".to_owned(),
        }
    }

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn hash(number: u8) -> [u8; 32] {
        [number; 32]
    }

    async fn invite(store: &Store, by: &Acting, new: &NewInvitation) -> Invitation {
        store
            .invite(by, new, None, now())
            .await
            .unwrap()
            .into_inner()
    }

    async fn full(store: &Store, person: &Person) -> FullySignedIn {
        let full = decide_fully_signed_in(store, person.person, person.session, now()).await;
        full.unwrap().unwrap()
    }

    /// The places, roles and groups in an organization, but for those of the fixture.
    async fn members(fixture: &Fixture, side: &Side) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(m.name || ' ' || m.address || ' ' || concat_ws('+',
                (SELECT string_agg(r.key, '+') FROM membership_roles h
                    JOIN roles r ON r.id = h.role_id WHERE h.membership_id = m.id),
                (SELECT string_agg(g.name, '+') FROM group_members i
                    JOIN groups g ON g.id = i.group_id WHERE i.membership_id = m.id)),
                ', ' ORDER BY m.id), '')
            FROM memberships m WHERE m.organization_id = '{}' AND m.ended_at IS NULL
                AND m.name NOT IN ('admin', 'member', 'shared')",
            side.organization
        );
        fixture.database.value(sql).await
    }

    async fn verified(fixture: &Fixture, address: &str) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg((verified_at IS NOT NULL)::text, ' '), 'nobody')
            FROM person_emails WHERE address = '{address}'"
        );
        fixture.database.value(sql).await
    }

    /// Refusal R18, in the store.
    #[tokio::test]
    async fn of_50_who_use_a_link_at_once_one_gets_in() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        for (number, link) in [
            by_hand(hash(1)),
            by_mail(hash(2), a.organization, MailRoute::Installation),
        ]
        .into_iter()
        .enumerate()
        {
            let hash = link.hash;
            let new = NewInvitation {
                link,
                role: Role::Helper,
                groups: vec![hallkeep_core::Ref::Id(a.group)],
                ..new(&format!("robin-{number}@example.com"), hash)
            };
            invite(store, &by, &new).await;
            // Two copies of the program, half of whose visitors are signed in as one other person.
            let other = open(&fixture.database.url()).await;
            let signed_in = Arc::new(full(store, &fixture.b.admin).await);
            let mut all = JoinSet::new();
            for one in 0..50 {
                let (store, signed_in) = (store.clone(), signed_in.clone());
                let store = if one % 4 < 2 { store } else { other.clone() };
                all.spawn(async move {
                    // More than one organization's line takes at once, so some are told to try again.
                    loop {
                        let joined = if one % 2 == 0 && number == 0 {
                            joins(&store, hash, &signed_in, None).await
                        } else {
                            store.join_as_new(hash, &person(), now()).await
                        };
                        match joined {
                            Err(Error::Busy | Error::Unavailable) => {}
                            joined => return joined.unwrap(),
                        }
                    }
                });
            }
            let all = within_a_minute("50 who join", all.join_all()).await;
            let joined = all.iter().filter(|one| **one == Accepted::Joined).count();
            assert_eq!(joined, 1, "{all:?}");
            let others = [
                Accepted::LinkOver,
                Accepted::MemberAlready,
                Accepted::Joined,
            ];
            assert!(all.iter().all(|one| others.contains(one)), "{all:?}");
            assert_eq!(store.invited(hash, now()).await, Ok(None));
            let there = members(&fixture, a).await;
            assert_eq!(there.matches("@example.com").count(), number + 1, "{there}");
            assert_eq!(there.matches("helper+staff").count(), number + 1, "{there}");
        }
        // Nothing is left of those who were too late.
        let people = "SELECT count(*) FROM people p
            WHERE NOT EXISTS (SELECT FROM memberships WHERE person_id = p.id)";
        assert_eq!(fixture.database.value(people).await, "0");
    }

    /// Refusal R18, for a link that ended, was sent again or is too old.
    #[tokio::test]
    async fn a_link_that_is_over_lets_nobody_in() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let signed_in = full(store, &fixture.b.admin).await;
        let over = async |link: [u8; 32], at: OffsetDateTime, why: &str| {
            assert_eq!(store.invited(link, at).await, Ok(None), "{why}");
            let new = store.join_as_new(link, &person(), at).await;
            assert_eq!(new, Ok(Accepted::LinkOver), "{why}");
            let keeps = Keeps::default();
            let none = NameParts::default();
            let old = store.join(link, &signed_in, &keeps, None, &none, at).await;
            assert_eq!(old, Ok(Accepted::LinkOver), "{why}");
            assert_eq!(members(&fixture, a).await, "", "{why}");
        };
        over(hash(9), now(), "made up").await;

        let ended = invite(store, &by, &new("a@example.com", hash(1))).await;
        assert!(store.invited(hash(1), now()).await.unwrap().is_some());
        let is = store.end_invitation(&by, ended.id, now()).await.unwrap();
        assert!(matches!(is.state, InvitationState::Ended(_)));
        over(hash(1), now(), "ended").await;

        let first = invite(store, &by, &new("b@example.com", hash(2))).await;
        let link = by_hand(hash(3));
        let second = store.invite_again(&by, first.id, &link, now()).await;
        let second = second.unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(second.state, InvitationState::Open);
        over(hash(2), now(), "sent again").await;
        assert!(store.invited(hash(3), now()).await.unwrap().is_some());

        // To the very moment that it says.
        let late = second.expires_at;
        over(hash(3), late, "expired").await;
        let is = store.invitation(&by, second.id, late).await.unwrap();
        assert_eq!(is.state, InvitationState::Expired);
        let just = late - Duration::MICROSECOND;
        assert!(store.invited(hash(3), just).await.unwrap().is_some());
    }

    /// Refusal R19. What was given is judged by what whoever invited may do when somebody accepts.
    #[tokio::test]
    async fn an_invitation_gives_nothing_that_whoever_made_it_may_not_give_now() {
        const LEFT: &str = "UPDATE memberships SET ended_at = now() WHERE id = '$member'";
        const BACK: &str = "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL WHERE id = '$member';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, '$member', id FROM roles WHERE key = 'admin'
                AND organization_id = '$organization'";
        // Who invites, as what, and then what happens.
        let table: &[(&str, Role, &str, bool)] = &[
            ("person", Role::Admin, "SELECT", true),
            ("person", Role::Admin, LEFT, false),
            ("person", Role::Member, LEFT, false),
            (
                "person",
                Role::Member,
                "UPDATE people SET disabled_at = now() WHERE id = '$person'",
                false,
            ),
            (
                "person",
                Role::Member,
                "UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE key = 'helper'
                    AND organization_id = '$organization') WHERE membership_id = '$member'",
                false,
            ),
            (
                "person",
                Role::Member,
                "UPDATE sessions SET revoked_at = now() WHERE person_id = '$person'",
                true,
            ),
            ("agent", Role::Admin, "SELECT", true),
            ("agent", Role::Member, LEFT, false),
            (
                "agent",
                Role::Member,
                "UPDATE agents SET ended_at = now() WHERE name = 'ops'",
                false,
            ),
            (
                "agent",
                Role::Member,
                "UPDATE keys SET ended_at = now() WHERE made_by_membership IS NOT NULL",
                false,
            ),
            (
                "agent",
                Role::Member,
                "UPDATE agents SET role_id = (SELECT id FROM roles WHERE key = 'auditor'
                    AND organization_id = '$organization') WHERE name = 'ops'",
                false,
            ),
            // It gets the next one before that, as it should.
            (
                "agent",
                Role::Admin,
                "SET session_replication_role = replica;
                    UPDATE keys SET expires_at = now() WHERE made_by_membership IS NOT NULL",
                true,
            ),
            ("operator", Role::Owner, LEFT, true),
        ];
        for (who, role, sql, works) in table {
            let fixture = Fixture::create().await;
            fixture.agents_need_no_approval().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let admin = inside(store, a, &a.admin).await;
            let key = NewKey {
                agent: "ops".to_owned(),
                role: Some(Role::Admin),
                read_only: false,
                apps: None,
                expires_at: now() + Duration::DAY,
                may_end_sooner: true,
                hash: hash(7),
            };
            store.add_key(&admin, &key, None, now()).await.unwrap();
            let by = match *who {
                "person" => admin,
                "agent" => decide_key(store, hash(7), now()).await.unwrap().unwrap(),
                _ => Acting::operator(a.organization),
            };
            let new = NewInvitation {
                role: *role,
                ..new("robin@example.com", hash(1))
            };
            let made = invite(store, &by, &new).await;
            let fill = |sql: &str| {
                sql.replace("$member", &a.admin.membership.to_string())
                    .replace("$person", &a.admin.person.as_uuid().to_string())
                    .replace("$organization", &a.organization.to_string())
            };
            fixture.database.run(fill(sql)).await;
            let found = store.invited(hash(1), now()).await.unwrap();
            assert_eq!(found.is_some(), *works, "{who} {sql}");
            let operator = Acting::operator(a.organization);
            let shown = store.invitation(&operator, made.id, now()).await.unwrap();
            let state = if *works {
                InvitationState::Open
            } else {
                InvitationState::Suspended
            };
            assert_eq!(shown.state, state, "{who} {sql}");
            let of_list = InvitationFilter {
                address: Some("ROBIN@example.com".to_owned()),
                ..InvitationFilter::default()
            };
            let page = Page {
                after: None,
                limit: 10,
            };
            let listed = store.invitations(&operator, &of_list, &page, now());
            assert_eq!(listed.await.unwrap().items, [shown]);
            if *sql == LEFT && *who != "operator" {
                // Whoever comes back does not bring back what they gave before.
                fixture.database.run(fill(BACK)).await;
                assert_eq!(store.invited(hash(1), now()).await, Ok(None), "{who}");
            }
            let joined = store.join_as_new(hash(1), &person(), now()).await.unwrap();
            assert_eq!(joined == Accepted::Joined, *works, "{who} {sql}");
        }
    }

    /// Refusal R19: one of the two goes first, and an invitation that comes second gives nothing.
    #[tokio::test]
    async fn a_role_that_is_taken_while_the_invitation_is_used_counts() {
        for take_first in [true, false] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let by = inside(store, a, &a.admin).await;
            let new = NewInvitation {
                role: Role::Admin,
                ..new("robin@example.com", hash(1))
            };
            invite(store, &by, &new).await;
            // The first of them stands still halfway, until the second waits as well.
            let halfway = if take_first {
                "SELECT FROM membership_roles WHERE membership_id = $1 FOR UPDATE"
            } else {
                "SELECT FROM invitations WHERE made_by_membership = $1 FOR UPDATE"
            };
            // Another copy, because within one they wait for each other before the database.
            let copy = open(&fixture.database.url()).await;
            let mut holds = fixture.database.superuser().await;
            holds.execute("BEGIN").await.unwrap();
            let membership = a.admin.membership.as_uuid();
            let held = sqlx::query(halfway).bind(membership).execute(&mut holds);
            assert_eq!(held.await.unwrap().rows_affected(), 1);

            let operator = Acting::operator(a.organization);
            let take = async {
                fixture
                    .database
                    .until_waiting(i64::from(!take_first), || false)
                    .await;
                store
                    .take_role(&operator, a.admin.membership, Role::Admin)
                    .await
            };
            let join = async {
                fixture
                    .database
                    .until_waiting(i64::from(take_first), || false)
                    .await;
                copy.join_as_new(hash(1), &person(), now()).await
            };
            let release = async {
                fixture.database.until_waiting(2, || false).await;
                holds.execute("COMMIT").await.unwrap();
            };
            let (taken, joined, ()) = tokio::join!(take, join, release);
            taken.unwrap();
            let expected = if take_first {
                Accepted::LinkOver
            } else {
                Accepted::Joined
            };
            assert_eq!(joined, Ok(expected), "take first: {take_first}");
            let there = if take_first {
                ""
            } else {
                "Robin Vega robin@example.com admin"
            };
            assert_eq!(members(&fixture, a).await, there);
        }
    }

    #[tokio::test]
    async fn nobody_invites_or_ends_above_their_own_role() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let owner = NewInvitation {
            role: Role::Owner,
            ..new("robin@example.com", hash(1))
        };
        let above = Error::NotAllowed(NotAllowed::AboveOwnRole);
        let refused = store.invite(&admin, &owner, None, now()).await;
        assert_eq!(refused, Err(above.clone()));
        let operator = Acting::operator(a.organization);
        let made = invite(store, &operator, &owner).await;
        let link = by_hand(hash(2));
        let again = store.invite_again(&admin, made.id, &link, now()).await;
        assert_eq!(again, Err(above.clone()));
        let ended = store.end_invitation(&admin, made.id, now()).await;
        assert_eq!(ended, Err(above.clone()));
        assert!(store.invited(hash(1), now()).await.unwrap().is_some());

        // The same for what an owner is called, which is how whoever runs the machine finds them.
        let give = store.give_role(&operator, a.shared.membership, Role::Owner);
        give.await.unwrap();
        let change = MemberChange {
            address: Some("admin@example.com".to_owned()),
            ..MemberChange::default()
        };
        let changed = store.change_person(&admin, a.shared.membership, None, &change);
        assert_eq!(changed.await, Err(above.clone()));
        let ended = store.end_membership(&admin, a.shared.membership, now());
        assert_eq!(ended.await, Err(above));
        // Another organization's is not there.
        let other = inside(store, &fixture.b, &fixture.b.admin).await;
        let missing: Error = Failure::NotFound(Thing::Invitation).into();
        let ended = store.end_invitation(&other, made.id, now()).await;
        assert_eq!(ended, Err(missing.clone()));
        assert_eq!(store.invitation(&other, made.id, now()).await, Err(missing));
        let missing = Failure::NotFound(Thing::Person).into();
        let changed = store.change_person(&other, a.member.membership, None, &change);
        assert_eq!(changed.await, Err(missing));
    }

    /// A file changes first and last names by a way of its own. A plan with such a change is refused to who may not
    /// make it before it comes here, and here it is refused again.
    #[tokio::test]
    async fn a_file_changes_no_owners_names_for_who_is_not_one() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let operator = Acting::operator(a.organization);
        let give = store.give_role(&operator, a.shared.membership, Role::Owner);
        give.await.unwrap();
        let change = &MemberChange {
            given_name: Some(Some("Robin".to_owned())),
            ..MemberChange::default()
        };
        let renames = async |by: &Acting, who| {
            let work = |mut tx: Tx<InOrganization>, own: Judged| async move {
                tx.change_name_parts(&own, by, who, change).await?;
                Ok((tx, ()))
            };
            store.change(by, Permission::ManagePeople, work).await
        };
        let above = Error::NotAllowed(NotAllowed::AboveOwnRole);
        assert_eq!(renames(&admin, a.shared.membership).await, Err(above));
        // Another's they may change, and whoever runs the machine changes an owner's.
        assert_eq!(renames(&admin, a.member.membership).await, Ok(()));
        assert_eq!(renames(&operator, a.shared.membership).await, Ok(()));
    }

    /// Refusal R12: an address is verified by what came to it, and by nothing that an admin could do.
    #[tokio::test]
    async fn only_a_link_that_the_installation_mailed_verifies_an_address() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        for (number, link, is_verified) in [
            (1, by_hand(hash(1)), "false"),
            (
                2,
                by_mail(hash(2), a.organization, MailRoute::Organization),
                "false",
            ),
            (
                3,
                by_mail(hash(3), a.organization, MailRoute::Installation),
                "true",
            ),
        ] {
            let address = format!("robin-{number}@example.com");
            let invitation = NewInvitation {
                link,
                ..new(&address, hash(number))
            };
            invite(store, &by, &invitation).await;
            assert_eq!(verified(&fixture, &address).await, "nobody");
            let joined = store.join_as_new(hash(number), &person(), now()).await;
            assert_eq!(joined, Ok(Accepted::Joined));
            assert_eq!(verified(&fixture, &address).await, is_verified, "{number}");
        }

        // Someone who signs in already gets no address by it: whoever reads what comes to it could have
        // passed the link on to them, and get into what is theirs with it later.
        let invitation = NewInvitation {
            link: by_mail(hash(4), a.organization, MailRoute::Installation),
            ..new("mallory@example.com", hash(4))
        };
        invite(store, &by, &invitation).await;
        let robin = &fixture.b.member;
        let robin = full(store, robin).await;
        let joined = joins(store, hash(4), &robin, None).await;
        assert_eq!(joined, Ok(Accepted::Joined));
        assert_eq!(verified(&fixture, "mallory@example.com").await, "false");
    }

    /// Refusal R13. The admin is told the same, and whoever has a link that anyone could have got.
    #[tokio::test]
    async fn nobody_is_told_that_an_address_is_known_elsewhere() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        // The second belongs to somebody in the other organization, and to them alone.
        let mut told = Vec::new();
        for (number, address) in [(1, "nobody@example.com"), (2, "member-b@example.com")] {
            let own = by_mail(hash(number + 10), a.organization, MailRoute::Organization);
            let shown = |mut one: Invitation| {
                one.id = InvitationId::from_uuid(Uuid::nil());
                one.address = String::new();
                one.created_at = OffsetDateTime::UNIX_EPOCH;
                one.expires_at = OffsetDateTime::UNIX_EPOCH;
                format!("{one:?}")
            };
            let made = invite(store, &by, &new(address, hash(number))).await;
            let says = store.invited(hash(number), now()).await.unwrap().unwrap();
            assert!(!says.is_known);
            let again = store.invite_again(&by, made.id, &own, now()).await.unwrap();
            let says = store.invited(hash(number + 10), now()).await;
            assert!(!says.unwrap().unwrap().is_known);
            let ended = store.end_invitation(&by, again.id, now()).await.unwrap();
            let ended = matches!(ended.state, InvitationState::Ended(_));
            let mailed = NewInvitation {
                link: by_mail(hash(number + 20), a.organization, MailRoute::Installation),
                ..new(address, hash(number + 20))
            };
            let mailed = invite(store, &by, &mailed).await;
            told.push((shown(made), shown(again), ended, shown(mailed)));
        }
        assert_eq!(told[0], told[1]);
        // Whoever the installation's letter came to has shown that it is theirs, and signs in.
        let says = store.invited(hash(21), now()).await.unwrap().unwrap();
        assert!(!says.is_known);
        let says = store.invited(hash(22), now()).await.unwrap().unwrap();
        assert!(says.is_known);
        let joined = store.join_as_new(hash(22), &person(), now()).await;
        assert_eq!(joined, Ok(Accepted::IsKnown));
        assert!(store.invited(hash(22), now()).await.unwrap().is_some());
    }

    /// An organization gives the mailbox of whoever left to the next one, who is somebody else. So who reads
    /// the mail of an address now takes it over from somebody who belongs nowhere, and becomes nobody.
    #[tokio::test]
    async fn an_address_goes_over_from_whoever_belongs_nowhere_and_from_nobody_else() {
        let fixture = Fixture::create().await;
        let (store, database) = (&fixture.store, &fixture.database);
        let (a, b) = (&fixture.a, &fixture.b);
        let by = inside(store, b, &b.admin).await;
        let (address, sam) = ("member-a@example.com", a.member.person);
        let mailed = NewInvitation {
            link: by_mail(hash(1), b.organization, MailRoute::Installation),
            ..new(address, hash(1))
        };
        invite(store, &by, &mailed).await;
        let says = async |link| {
            let says = store.invited(link, now()).await.unwrap().unwrap();
            (says.is_known, says.has_left)
        };
        // They belong to the other organization, or whoever runs the machine keeps them out.
        let (new_one, id) = (person(), sam.as_uuid());
        let leave = format!("UPDATE memberships SET ended_at = now() WHERE person_id = '{id}'");
        let disable = format!("{leave}; UPDATE people SET disabled_at = now() WHERE id = '{id}'");
        for before in ["SELECT 1", &disable] {
            database.run(before).await;
            assert_eq!(says(hash(1)).await, (true, false));
            let joined = store.join_as_new(hash(1), &new_one, now()).await;
            assert_eq!(joined, Ok(Accepted::IsKnown));
            assert_eq!(fixture.person_at(address).await, Ok(Some(sam)));
        }
        let enable = format!(
            "UPDATE people SET disabled_at = NULL WHERE id = '{id}'; DELETE FROM jobs;
            INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (uuidv7(), '{id}', 'home@example.com', now());
            INSERT INTO email_codes (id, browser_hash, address, purpose, sealed, expires_at)
                VALUES (uuidv7(), decode(repeat('00', 32), 'hex'), '{address}', 'sign_in', '',
                    now() + interval '9 minutes');
            INSERT INTO recovery_links (person_id, token_hash, sent_to, expires_at)
                VALUES ('{id}', decode(repeat('09', 32), 'hex'), '{address}', now() + interval '1 hour')"
        );
        database.run(enable).await;
        sign_in_again(&fixture).await;
        assert_eq!(says(hash(1)).await, (false, true));
        // Nobody is told so who can have the link from somebody else.
        let link = by_hand(hash(2));
        let by_a = inside(store, a, &a.admin).await;
        invite(
            store,
            &by_a,
            &NewInvitation {
                link,
                ..new(address, hash(2))
            },
        )
        .await;
        assert_eq!(says(hash(2)).await, (false, false));
        assert!(
            store
                .recovering(hash(9), hash(9), now())
                .await
                .unwrap()
                .is_some()
        );

        let joined = store.join_as_new(hash(1), &new_one, now()).await;
        assert_eq!(joined, Ok(Accepted::Joined));
        assert_eq!(fixture.person_at(address).await, Ok(Some(new_one.id)));
        // What was under way to it as theirs is over, and whoever was in as them is out.
        assert_eq!(store.recovering(hash(9), hash(9), now()).await, Ok(None));
        let open = format!(
            "SELECT count(*) FROM email_codes WHERE used_at IS NULL AND address = '{address}'"
        );
        assert_eq!(database.value(open).await, "0");
        let open = format!(
            "SELECT count(*) FROM sessions WHERE revoked_at IS NULL AND person_id = '{id}'"
        );
        assert_eq!(database.value(open).await, "0");
        // The rest is theirs as before.
        assert_eq!(fixture.person_at("home@example.com").await, Ok(Some(sam)));
        assert_eq!(store.has(sam).await.unwrap().passkeys, 1);
        // No organization is told who they were, nor that somebody else had it.
        let told = "SELECT count(*) FROM audit_log WHERE kind = 'address_taken_back'";
        assert_eq!(database.value(told).await, "0");
    }

    #[tokio::test]
    async fn of_many_who_take_an_address_over_at_once_one_does() {
        for _ in 0..5 {
            let fixture = Fixture::create().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            let (address, sam) = ("member-a@example.com", &a.member);
            for (number, side) in [(1, a), (2, b)] {
                let by = Acting::operator(side.organization);
                let link = by_mail(hash(number), side.organization, MailRoute::Installation);
                let leave = format!(
                    "UPDATE memberships SET ended_at = now() - interval '1 minute'
                        WHERE person_id = '{}' AND ended_at IS NULL",
                    sam.person.as_uuid()
                );
                fixture.database.run(leave).await;
                invite(
                    store,
                    &by,
                    &NewInvitation {
                        link,
                        ..new(address, hash(number))
                    },
                )
                .await;
            }
            sign_in_again(&fixture).await;
            invite(
                store,
                &Acting::operator(b.organization),
                &new("sam@example.com", hash(3)),
            )
            .await;
            let as_themselves = full(store, sam).await;
            let keeps = everything(store, hash(3), &as_themselves).await;
            let mut all = JoinSet::new();
            let join = {
                let store = store.clone();
                async move {
                    store
                        .join(
                            hash(3),
                            &as_themselves,
                            &keeps,
                            None,
                            &NameParts::default(),
                            now(),
                        )
                        .await
                }
            };
            let mut join = Some(join);
            for number in 0..50 {
                if number == 10 {
                    all.spawn(join.take().unwrap());
                }
                let store = store.clone();
                all.spawn(async move {
                    let new = person();
                    store.join_as_new(hash(1 + number % 2), &new, now()).await
                });
            }
            let all = all.join_all().await;
            let joined = all.iter().filter(|one| **one == Ok(Accepted::Joined));
            assert_eq!(joined.count(), 1, "{all:?}");
            assert!(all.iter().all(Result::is_ok), "{all:?}");
            let holds = "SELECT count(*) FROM person_emails WHERE verified_at IS NOT NULL
                AND address = 'member-a@example.com'";
            assert_eq!(fixture.database.value(holds).await, "1");
        }
    }

    #[tokio::test]
    async fn whoever_signs_in_already_joins_as_themselves() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let robin = full(store, &b.member).await;
        let named = NewInvitation {
            name: Some("Robin of B".to_owned()),
            role: Role::Auditor,
            groups: vec![hallkeep_core::Ref::Name("staff".to_owned())],
            ..new("robin@example.com", hash(1))
        };
        invite(store, &by, &named).await;
        let link = store.invited(hash(1), now()).await.unwrap().unwrap();
        // The address that is invited is not asked about.
        let invited_as = async || {
            let joins = asked(store, hash(1), &robin).await;
            assert_eq!(addresses(&joins), ["member-b@example.com"]);
            assert!(!joins.needs_passkey(&ticks(&joins, |_| true)));
            joins.is_theirs
        };
        assert!(!invited_as().await);
        for (at, is_theirs) in [("NULL", false), ("now()", true)] {
            let show = format!(
                "DELETE FROM person_emails WHERE address = 'robin@example.com';
                INSERT INTO person_emails (id, person_id, address, verified_at)
                    VALUES (uuidv7(), '{}', 'Robin@example.com', {at})",
                robin.person().as_uuid()
            );
            fixture.database.run(show).await;
            assert_eq!(invited_as().await, is_theirs);
        }
        let people = "SELECT count(*) FROM people";
        let before = fixture.database.value(people).await;
        let joined = joins(store, hash(1), &robin, None).await;
        assert_eq!(joined, Ok(Accepted::Joined));
        assert_eq!(fixture.database.value(people).await, before);
        let there = "Robin of B robin@example.com auditor+staff";
        assert_eq!(members(&fixture, a).await, there);
        let session = b.member.session;
        let inside_a = decide_inside(store, robin.person(), a.organization, session, now());
        assert_eq!(inside_a.await.unwrap().unwrap().role(), Role::Auditor);

        // Who belongs there leaves another link as it is.
        invite(store, &by, &new("second@example.com", hash(2))).await;
        let joined = joins(store, hash(2), &robin, None).await;
        assert_eq!(joined, Ok(Accepted::MemberAlready));
        let invited = store.invited_as(&link, robin.person(), None).await;
        assert_eq!(invited, Ok(InvitedAs::MemberAlready));
        assert!(store.invited(hash(2), now()).await.unwrap().is_some());

        // Whoever signed out a moment before, or was disabled, is not brought in.
        let two = [&b.admin, &fixture.b.shared];
        let signed_in = [full(store, two[0]).await, full(store, two[1]).await];
        let end = store.end_session(two[0].person, two[0].session, now());
        end.await.unwrap();
        let disable = "UPDATE people SET disabled_at = now() WHERE id = ";
        let disable = format!("{disable}'{}'", two[1].person.as_uuid());
        fixture.database.run(disable).await;
        let leave = format!(
            "UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            a.shared.membership
        );
        fixture.database.run(leave).await;
        invite(store, &by, &new("third@example.com", hash(3))).await;
        for who in signed_in {
            let joined = joins(store, hash(3), &who, None).await;
            assert_eq!(joined, Ok(Accepted::SignedOut));
        }
        assert_eq!(members(&fixture, a).await, there);
        assert!(store.invited(hash(3), now()).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn whoever_comes_back_begins_with_nothing_and_is_known_to_apps_as_before() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let robin = &a.admin;
        let by = inside(store, a, robin).await;
        let (_, key) = agent(store, a, "other", hash(8)).await;
        let new_key = NewKey {
            agent: "robins".to_owned(),
            role: Some(Role::Admin),
            read_only: false,
            apps: None,
            expires_at: now() + Duration::DAY,
            may_end_sooner: false,
            hash: hash(7),
        };
        store.add_key(&by, &new_key, None, now()).await.unwrap();
        let group = hallkeep_core::Ref::Id(a.group);
        store
            .add_to_group(&operator, &group, robin.membership)
            .await
            .unwrap();
        let sql = "UPDATE memberships SET external_id = 'e-1' WHERE id = ";
        fixture
            .database
            .run(format!("{sql}'{}'", robin.membership))
            .await;
        // Two that Robin could have kept: one that they made, and one to somebody else.
        invite(store, &by, &new("own@example.com", hash(1))).await;
        invite(store, &operator, &new("other@example.com", hash(2))).await;
        // And one that waits for them.
        invite(store, &operator, &new("robin@example.com", hash(3))).await;
        let called = MemberChange {
            given_name: Some(Some("Robin".to_owned())),
            family_name: Some(Some("Stone".to_owned())),
            address: Some("ROBIN@example.com".to_owned()),
            ..MemberChange::default()
        };
        store
            .change_person(&operator, robin.membership, None, &called)
            .await
            .unwrap();
        let subject = format!(
            "SELECT subject FROM subjects WHERE organization_id = '{}' AND person_id = '{}'",
            a.organization,
            robin.person.as_uuid()
        );
        let known_as = fixture.database.value(&*subject).await;

        let ended = store.end_membership(&operator, robin.membership, now());
        let report = ended.await.unwrap();
        let was = store.person(&operator, robin.membership).await.unwrap();
        assert!(was.ended_at.is_some());
        assert_eq!((was.roles.len(), was.groups.len()), (0, 0));
        let keys: Vec<_> = report
            .keys
            .iter()
            .map(|key| (&*key.agent.name, key.role))
            .collect();
        assert_eq!(keys, [("robins", None)]);
        assert!(decide_key(store, hash(8), now()).await.unwrap().is_ok());
        let _ = key;
        for link in [1, 3] {
            assert_eq!(store.invited(hash(link), now()).await, Ok(None), "{link}");
        }

        // They signed in here only, so their session is over with it, and they sign in again.
        let start = store.start_session(robin.person, SignedInBy::Passkey, hash(5), now());
        let session = start.await.unwrap().unwrap();
        let again = decide_fully_signed_in(store, robin.person, session, now()).await;
        let again = again.unwrap().unwrap();
        let joined = joins(store, hash(2), &again, None).await;
        assert_eq!(joined, Ok(Accepted::LinkOver), "made before they left");

        let back = NewInvitation {
            role: Role::Helper,
            ..new("back@example.com", hash(4))
        };
        let other = a.member.membership;
        let admin = store.give_role(&operator, other, Role::Admin).await;
        admin.unwrap();
        let admin = inside(store, a, &a.member).await;
        invite(store, &admin, &back).await;
        let joined = joins(store, hash(4), &again, None).await;
        assert_eq!(joined, Ok(Accepted::Joined));
        let is = store.person(&operator, robin.membership).await.unwrap();
        assert_eq!(is.ended_at, None);
        assert_eq!(is.roles, BTreeSet::from([Role::Helper]));
        assert_eq!((is.groups, is.external_id), (vec![], None));
        assert_eq!(is.address, "back@example.com");
        // Nor the names that they had: they said neither when they came back.
        assert_eq!((is.given_name, is.family_name), (None, None));
        // They say so by joining, though it is not the address that they had here before.
        let said = "SELECT address_said FROM memberships WHERE id = ";
        let said = format!("{said}'{}'", robin.membership);
        assert_eq!(fixture.database.value(said).await, "true");
        // Whoever answers what they ask for goes by this: an admin's change is told from the return, however
        // soon it comes.
        let as_joined = format!(
            "SELECT changed_at = back_since FROM memberships WHERE id = '{}'",
            robin.membership
        );
        assert_eq!(fixture.database.value(&*as_joined).await, "true");
        let reported = store.departure(&operator, robin.membership, now()).await;
        let Ok(hallkeep_core::Reported::Of(report)) = reported else {
            panic!("{reported:?}");
        };
        let ago = now() - report.back_since.unwrap();
        assert!(report.is_here && ago.abs() < Duration::MINUTE, "{ago}");
        let wrote = is.changed.unwrap().by;
        assert!(matches!(wrote, hallkeep_core::Maker::Person(one) if one.id == other));
        assert_eq!(fixture.database.value(&*subject).await, known_as);
        let change = store.change_person(&operator, robin.membership, None, &called);
        change.await.unwrap();
        assert_eq!(fixture.database.value(&*as_joined).await, "false");
        let access = "SELECT count(*) FROM access WHERE membership_id = ";
        let access = format!("{access}'{}'", robin.membership);
        assert_eq!(fixture.database.value(access).await, "0");
        // Their key, and the invitation that they made, stay shut also when they are an admin again.
        let role = store.give_role(&operator, robin.membership, Role::Admin);
        role.await.unwrap();
        assert!(decide_key(store, hash(7), now()).await.unwrap().is_err());
        assert_eq!(store.invited(hash(1), now()).await, Ok(None));
    }

    #[tokio::test]
    async fn a_passkey_comes_with_the_invitation_where_nothing_else_gets_them_in() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let robin = full(store, &b.member).await;
        let person = robin.person();
        let id = person.as_uuid();
        fixture
            .database
            .run(format!("DELETE FROM passkeys WHERE person_id = '{id}'"))
            .await;
        let rules = r#"UPDATE organizations SET rules = '{"methods": ["passkey"]}' WHERE id = "#;
        fixture
            .database
            .run(format!("{rules}'{}'", a.organization))
            .await;
        invite(store, &by, &new("robin@example.com", hash(1))).await;
        let all = asked(store, hash(1), &robin).await;
        assert!(all.needs_passkey(&ticks(&all, |_| true)));
        let joined = joins(store, hash(1), &robin, None).await;
        assert_eq!(joined, Ok(Accepted::NeedsPasskey));
        assert_eq!(members(&fixture, a).await, "");
        let passkey = passkey(Uuid::now_v7());
        let joined = joins(store, hash(1), &robin, Some(&passkey)).await;
        assert_eq!(joined, Ok(Accepted::Joined));
        let ids = store.passkey_ids(person, "login.example.com").await;
        assert_eq!(ids, Ok(vec![passkey.credential_id]));
    }

    #[tokio::test]
    async fn an_address_is_invited_once_and_only_so_many_are() {
        let fixture = Fixture::create().await;
        fixture.was_made_by_no_sign_up().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let made = invite(store, &by, &new("robin@example.com", hash(1))).await;
        let again = store
            .invite(&by, &new("Robin@Example.com", hash(2)), None, now())
            .await;
        let already = InvitationFailure::InvitedAlready(made.id);
        assert_eq!(again, Err(already.into()));
        let member = store
            .invite(&by, &new("MEMBER@example.com", hash(2)), None, now())
            .await;
        let already = InvitationFailure::MemberAlready(a.member.membership);
        assert_eq!(member, Err(already.into()));

        // Sent twice, it is made once.
        let once = Once {
            key: "one".to_owned(),
            request: "{}".to_owned(),
        };
        let twice = new("twice@example.com", hash(3));
        let first = store.invite(&by, &twice, Some(&once), now()).await.unwrap();
        let second = store.invite(&by, &twice, Some(&once), now()).await.unwrap();
        assert!(matches!(&first, Made::Now(_)) && matches!(&second, Made::Before(_)));
        assert_eq!(first.into_inner(), second.into_inner());

        store.join_as_new(hash(1), &person(), now()).await.unwrap();
        let over: Error = InvitationFailure::AcceptedAlready.into();
        let ended = store.end_invitation(&by, made.id, now()).await;
        assert_eq!(ended, Err(over.clone()));
        let link = by_hand(hash(4));
        let sent = store.invite_again(&by, made.id, &link, now()).await;
        assert_eq!(sent, Err(over));

        let mut to_one = None;
        for number in 0..=LETTERS_TO_ONE_IN_A_DAY {
            let number = u8::try_from(number).unwrap();
            let link = by_mail(hash(50 + number), a.organization, MailRoute::Installation);
            let sent = match to_one {
                None => {
                    let new = NewInvitation {
                        link,
                        ..new("much@example.com", hash(50))
                    };
                    let made = store.invite(&by, &new, None, now()).await;
                    made.map(Made::into_inner)
                }
                Some(last) => store.invite_again(&by, last, &link, now()).await,
            };
            match sent {
                Ok(sent) => to_one = Some(sent.id),
                Err(refused) => {
                    assert_eq!(refused, InvitationFailure::TooManyLettersToOne.into());
                    assert_eq!(i64::from(number), LETTERS_TO_ONE_IN_A_DAY);
                    to_one = None;
                }
            }
        }
        assert_eq!(to_one, None);

        let fill = |count: i64, is_open: bool, kind: &str| {
            let ended = if is_open { "NULL" } else { "now()" };
            format!(
                "INSERT INTO invitations (id, organization_id, address, role_id, token_hash,
                    expires_at, revoked_at, by_mail, counted, letter_id)
                SELECT gen_random_uuid(), '{}', n || '-{kind}@example.com', '{}',
                    sha256(('{kind}' || n)::bytea), now() + interval '1 day', {ended}, true,
                    true, gen_random_uuid()
                FROM generate_series(1, {count}) n",
                a.organization, a.roles.member
            )
        };
        fixture
            .database
            .run(fill(LETTERS_IN_A_DAY, false, "sent"))
            .await;
        let letter = NewInvitation {
            link: by_mail(hash(70), a.organization, MailRoute::Installation),
            ..new("one-more@example.com", hash(70))
        };
        let refused = store.invite(&by, &letter, None, now()).await;
        let too_many = InvitationFailure::TooManyLetters(LETTERS_IN_A_DAY);
        assert_eq!(refused, Err(too_many.clone().into()));
        // Whoever runs it allows more. Six are there from before.
        let sent = LETTERS_IN_A_DAY + LETTERS_TO_ONE_IN_A_DAY;
        let refusing = store.with_letters_a_day(sent);
        let refused = refusing.invite(&by, &letter, None, now()).await;
        assert_eq!(refused, Err(InvitationFailure::TooManyLetters(sent).into()));
        let allowing = store.with_letters_a_day(sent + 1).with_connections(20);
        let made = invite(&allowing, &by, &letter).await;
        store.end_invitation(&by, made.id, now()).await.unwrap();
        // By hand that is no matter, nor through a mail server of its own that it has a login for. Without
        // one that server can be the installation's under any name.
        let own = |number: u8| NewInvitation {
            link: by_mail(hash(number), a.organization, MailRoute::Organization),
            ..new("one-more@example.com", hash(number))
        };
        let refused = store.invite(&by, &own(73), None, now()).await;
        assert_eq!(refused, Err(too_many.into()));
        fixture.database.run(WITH_LOGIN).await;
        let made = invite(store, &by, &own(74)).await;
        store.end_invitation(&by, made.id, now()).await.unwrap();
        invite(store, &by, &new("one-more@example.com", hash(71))).await;
        fixture
            .database
            .run(fill(OPEN_INVITATIONS, true, "open"))
            .await;
        let refused = store
            .invite(&by, &new("last@example.com", hash(72)), None, now())
            .await;
        assert_eq!(refused, Err(InvitationFailure::TooManyOpen.into()));
    }

    #[tokio::test]
    async fn what_came_of_a_letter_is_told_and_one_that_is_over_is_not_sent() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let mut ids = Vec::new();
        for (number, route) in [(1, MailRoute::Installation), (2, MailRoute::Organization)] {
            let new = NewInvitation {
                link: by_mail(hash(number), a.organization, route),
                ..new(&format!("robin-{number}@example.com"), hash(number))
            };
            let made = invite(store, &by, &new).await;
            assert_eq!(made.sending, Sending::Waiting { why: None });
            ids.push(made.id);
        }
        let sending = async |id| {
            let one = store.invitation(&by, id, now()).await.unwrap();
            one.sending
        };
        let said = || NotSentWhy::Said("Why.".to_owned());
        for (sql, installation, own) in [
            (
                "last_error = 'Why.'",
                Sending::Waiting {
                    why: Some(NotSentWhy::Installation),
                },
                Sending::Waiting { why: Some(said()) },
            ),
            (
                "last_error = 'Why.', refusals = 1",
                Sending::Waiting {
                    why: Some(NotSentWhy::InstallationRefused),
                },
                Sending::Waiting { why: Some(said()) },
            ),
            (
                "last_error = 'Why.', done_at = '2027-01-01Z'",
                Sending::NotSent {
                    why: Some(NotSentWhy::InstallationRefused),
                },
                Sending::NotSent { why: Some(said()) },
            ),
            // It may have gone before it was refused.
            (
                "last_error = 'Why.', unsure = 1",
                Sending::NotSent {
                    why: Some(NotSentWhy::InstallationUnsure),
                },
                Sending::NotSent { why: Some(said()) },
            ),
            (
                "last_error = NULL",
                Sending::Sent(time::macros::datetime!(2027-01-01 0:00 UTC)),
                Sending::Sent(time::macros::datetime!(2027-01-01 0:00 UTC)),
            ),
        ] {
            let sql = format!("UPDATE jobs SET {sql} WHERE kind LIKE 'send%mail'");
            fixture.database.run(sql).await;
            assert_eq!(sending(ids[0]).await, installation);
            assert_eq!(sending(ids[1]).await, own);
        }
        let new = NewInvitation {
            link: by_mail(hash(3), a.organization, MailRoute::Installation),
            ..new("late@example.com", hash(3))
        };
        let made = invite(store, &by, &new).await;
        let ended = store.end_invitation(&by, made.id, now()).await.unwrap();
        let why = Some(NotSentWhy::Said(NOT_NEEDED.to_owned()));
        assert_eq!(ended.sending, Sending::NotSent { why });
        let waiting = "SELECT count(*) FROM jobs WHERE done_at IS NULL AND kind LIKE 'send%mail'";
        assert_eq!(fixture.database.value(waiting).await, "0");

        // Nothing is left to go to a server of its own that was removed, and the other letters stay.
        for (number, route) in [(5, MailRoute::Organization), (6, MailRoute::Installation)] {
            let letter = NewInvitation {
                link: by_mail(hash(number), a.organization, route),
                ..tests_new(number)
            };
            ids.push(invite(store, &by, &letter).await.id);
        }
        store.remove_mail_settings(&by, None).await.unwrap();
        let why = Some(NotSentWhy::Said(OWN_SERVER_GONE.to_owned()));
        assert_eq!(sending(ids[2]).await, Sending::NotSent { why });
        assert_eq!(sending(ids[3]).await, Sending::Waiting { why: None });
        let hand = invite(store, &by, &tests_hand()).await;
        assert_eq!(hand.sending, Sending::ByHand);
    }

    #[tokio::test]
    async fn letters_that_failed_are_told_whatever_became_of_their_invitations() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let mut ids = Vec::new();
        for number in 1..=8 {
            let route = match number {
                2 => MailRoute::Organization,
                _ => MailRoute::Installation,
            };
            let letter = NewInvitation {
                link: by_mail(hash(number), a.organization, route),
                ..new(&format!("robin-{number}@example.com"), hash(number))
            };
            ids.push(invite(store, &by, &letter).await.id);
        }
        let at = time::macros::datetime!(2027-01-01 0:00 UTC);
        for (index, set) in [
            // Refused, and asked again at a time that is known.
            (
                0,
                "last_error = 'It said no.', refusals = 1, next_at = '2027-01-01 01:00Z'",
            ),
            // The own mail server does not answer, so nobody can say when.
            (
                1,
                "last_error = 'It said nothing.', next_at = '2027-01-01 00:00Z'",
            ),
            // Given up, and the invitation has ended since.
            (
                2,
                "last_error = 'No such mailbox.', refusals = 1, done_at = '2027-01-01'",
            ),
            // These did not fail.
            (3, "last_error = NULL, done_at = '2027-01-01'"),
            (4, "last_error = NULL"),
        ] {
            let sql = format!(
                "UPDATE jobs SET {set} WHERE id = (SELECT letter_id FROM invitations WHERE id = '{}')",
                ids[index].as_uuid()
            );
            fixture.database.run(sql).await;
        }
        let ended = format!(
            "UPDATE invitations SET revoked_at = now() WHERE id = '{}'",
            ids[2].as_uuid()
        );
        fixture.database.run(ended).await;
        // Nobody needs this one any more, which is no failure. Nor is it one that an app was not told.
        store.end_invitation(&by, ids[5], now()).await.unwrap();
        let of_others = format!(
            "INSERT INTO jobs (id, organization_id, kind, key, last_error)
            VALUES (gen_random_uuid(), '{}', 'tell_signed_out', 'told', 'It said no.');
            INSERT INTO jobs (id, kind, key, last_error)
            VALUES (gen_random_uuid(), 'send_recovery', 'recovery', 'It said no.');
            INSERT INTO jobs (id, organization_id, kind, key, last_error)
            VALUES (gen_random_uuid(), '{0}', 'send_mail', 'its invitation went', 'It said no.')",
            a.organization
        );
        fixture.database.run(of_others).await;

        let ask = async |by: &Acting, after, limit| {
            let found = store.failed_letters(by, Page { after, limit }, at).await;
            let found = found.unwrap();
            (found.items, found.more)
        };
        let (all, more) = ask(&by, None, 50).await;
        assert!(!more);
        let said = |why: &str| Some(NotSentWhy::Said(why.to_owned()));
        let told: Vec<_> = all
            .iter()
            .map(|one| {
                (
                    one.invitation,
                    one.sending.clone(),
                    one.again_at,
                    one.given_up_at,
                )
            })
            .collect();
        let refused = Some(NotSentWhy::InstallationRefused);
        assert_eq!(
            told,
            [
                (
                    ids[2],
                    Sending::NotSent {
                        why: refused.clone()
                    },
                    None,
                    Some(at)
                ),
                (
                    ids[1],
                    Sending::Waiting {
                        why: said("It said nothing.")
                    },
                    None,
                    None
                ),
                (
                    ids[0],
                    Sending::Waiting { why: refused },
                    Some(at + Duration::HOUR),
                    None
                ),
            ]
        );
        assert_eq!(all[0].address, "robin-3@example.com");
        // Page by page.
        let (first, more) = ask(&by, None, 2).await;
        assert!(more && first == all[..2]);
        let (rest, more) = ask(&by, Some(first[1].id), 2).await;
        assert!(!more && rest == all[2..]);
        assert_eq!(
            ask(&Acting::operator(b.organization), None, 50).await,
            (vec![], false)
        );
    }

    /// Every letter that can go out now, each taken by nobody else.
    async fn letters(store: &Store, at: OffsetDateTime) -> Vec<Job> {
        let taken = store.take_jobs(&Doing::default(), at).await.unwrap();
        let letters = taken.into_iter();
        letters
            .filter(|job| matches!(job.work, Work::SendMail | Work::SendOwnMail))
            .collect()
    }

    /// The mail server is given each letter and never says that it took it.
    #[tokio::test]
    async fn a_letter_that_may_have_arrived_goes_out_three_times_and_each_counts() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let mailed = |address: &str, number: u8, route| NewInvitation {
            link: by_mail(hash(number), a.organization, route),
            ..new(address, hash(number))
        };
        let first = mailed("robin@example.com", 1, MailRoute::Installation);
        let first = invite(store, &by, &first).await;
        // Whatever is queued by then can go out, however long the test took until there.
        let soon = || now() + Duration::seconds(5);
        let start = soon();
        let mut at = start;
        for (hours, sent) in [
            (0, true),
            (1, false),
            (1, true),
            (5, false),
            (1, true),
            (99, false),
        ] {
            at += Duration::hours(hours);
            let jobs = letters(store, at).await;
            assert_eq!(jobs.len(), usize::from(sent), "{hours} {}", at - start);
            for job in &jobs {
                store
                    .job_failed(job, Met::Unsure, "Why.", at)
                    .await
                    .unwrap();
            }
        }
        let is = store.invitation(&by, first.id, now()).await.unwrap();
        let why = Some(NotSentWhy::InstallationUnsure);
        assert_eq!(is.sending, Sending::NotSent { why });
        // Nor does anything else wait because of it.
        let silent = "SELECT count(*) FROM silent_lines WHERE line LIKE 'send_mail%'";
        assert_eq!(fixture.database.value(silent).await, "0");

        // Three were sent, and there is room for two.
        let mut last = first.id;
        for number in 2..=4 {
            let link = by_mail(hash(number), a.organization, MailRoute::Installation);
            let sent = store.invite_again(&by, last, &link, now()).await;
            if number == 4 {
                let too_many = InvitationFailure::TooManyLettersToOne;
                assert_eq!(sent, Err(too_many.into()));
            } else {
                last = sent.unwrap().id;
            }
        }
        // What was refused is undone after the answer, and holds the letter until then.
        let free = "SELECT count(*) FROM (SELECT FROM jobs
            WHERE done_at IS NULL AND line LIKE 'send_mail%' FOR NO KEY UPDATE SKIP LOCKED) free";
        let is_free = async || fixture.database.value(free).await == "1";
        until("the letter can be taken", is_free).await;
        // So none of them is sent another time.
        let start = soon();
        let waiting = letters(store, start).await;
        assert_eq!(waiting.len(), 1);
        for job in waiting {
            let failed = store.job_failed(&job, Met::Unsure, "Why.", start).await;
            assert_eq!(failed.unwrap().unwrap().again_at, None);
        }

        // Where an organization has a login of its own only the number of times is limited.
        fixture.database.run(WITH_LOGIN).await;
        for number in 10..16 {
            let address = format!("own-{number}@example.com");
            invite(
                store,
                &by,
                &mailed(&address, number, MailRoute::Organization),
            )
            .await;
        }
        let none = store.with_letters_a_day(0);
        let start = soon();
        let waiting = letters(&none, start).await;
        assert!(!waiting.is_empty());
        for job in waiting {
            let failed = none.job_failed(&job, Met::Unsure, "Why.", start).await;
            assert!(failed.unwrap().unwrap().again_at.is_some());
        }
        // And of the day's letters of the installation's, also when they are to others.
        let other = mailed("kim@example.com", 20, MailRoute::Installation);
        invite(store, &by, &other).await;
        let full = store.with_letters_a_day(6);
        let start = soon();
        let waiting = letters(&full, start).await;
        let job = waiting.into_iter().find(|job| job.work == Work::SendMail);
        let job = job.unwrap();
        let failed = full.job_failed(&job, Met::Unsure, "Why.", start).await;
        assert_eq!(failed.unwrap().unwrap().again_at, None);
        // One more than were sent is enough, and as many are not.
        let has_room = async |limit| {
            let sent = store.in_organization(a.organization, async |mut tx| {
                let (sent, _) = tx.letters_sent("lee@example.com", start).await?;
                tx.has_room_for_copy(job.id, sent + limit, start).await
            });
            sent.await.unwrap()
        };
        assert!(!has_room(0).await && has_room(1).await);
    }

    #[tokio::test]
    async fn a_letter_whose_link_does_not_work_is_held_back() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let new = NewInvitation {
            link: by_mail(hash(1), a.organization, MailRoute::Installation),
            ..new("robin@example.com", hash(1))
        };
        let letter = new.link.letter.as_ref().unwrap().job.id;
        invite(store, &by, &new).await;
        let held = async |at| {
            let held = store.letter_held_back(a.organization, letter, true, at);
            held.await.unwrap()
        };
        assert_eq!(held(now()).await, None);
        assert_eq!(held(now() + INVITATION_LASTS).await, Some(NOT_NEEDED));
        let other = store.letter_held_back(a.organization, JobId::new(), true, now());
        assert_eq!(other.await, Ok(None));
        // One that was not counted goes only where it need not be.
        for (number, login, is_held) in [
            (2, WITHOUT_LOGIN, None),
            (3, WITH_LOGIN, Some(OWN_LOGIN_GONE)),
        ] {
            fixture.database.run(login).await;
            let own = NewInvitation {
                link: by_mail(hash(number), a.organization, MailRoute::Organization),
                ..tests::new(&format!("own-{number}@example.com"), hash(number))
            };
            let letter = own.link.letter.as_ref().unwrap().job.id;
            invite(store, &by, &own).await;
            for (is_counted, expected) in [(false, None), (true, is_held)] {
                let held = store.letter_held_back(a.organization, letter, is_counted, now());
                assert_eq!(held.await, Ok(expected), "{login}");
            }
        }
        // Whoever invited may not any more, and later they may again.
        let role = |sql: &str| {
            format!(
                "{sql} WHERE membership_id = '{}'",
                a.admin.membership.as_uuid()
            )
        };
        let was = "CREATE TABLE public.was AS SELECT * FROM membership_roles";
        fixture.database.run(role(was)).await;
        fixture
            .database
            .run(role("DELETE FROM membership_roles"))
            .await;
        assert_eq!(held(now()).await, Some(MAY_NOT_NOW));
        let again = "INSERT INTO membership_roles SELECT * FROM public.was; DROP TABLE public.was";
        fixture.database.run(again).await;
        assert_eq!(held(now()).await, None);
    }

    /// An organization knows whom it had, and is told nothing of anybody else.
    #[tokio::test]
    async fn an_address_that_left_is_known_and_one_from_elsewhere_is_not() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let left = async |address: &str| {
            let left = store.who_left(&by, address).await.unwrap();
            left.map(|left| left.who.id)
        };
        assert_eq!(left("member@example.com").await, None, "still here");
        let ended = store.end_membership(&by, a.member.membership, now()).await;
        ended.unwrap();
        assert_eq!(left("MEMBER@example.com").await, Some(a.member.membership));
        for (number, address, was_here) in [
            (1, "member@example.com", true),
            // Somebody of the other organization, who signs in with it, and nobody.
            (2, "admin-b@example.com", false),
            (3, "nobody@example.com", false),
        ] {
            invite(store, &by, &new(address, hash(number))).await;
            let says = store.invited(hash(number), now()).await.unwrap().unwrap();
            assert_eq!(
                (says.was_here, says.is_known),
                (was_here, false),
                "{address}"
            );
            assert_eq!(left(address).await.is_some(), was_here, "{address}");
        }
    }

    /// Whoever invites reads of each address that leads to the same mailbox, the very one first, and never of somebody
    /// who is still here or belongs elsewhere.
    #[tokio::test]
    async fn whoever_had_the_mailbox_is_told_to_whoever_invites() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        for (member, address) in [
            (&a.member, "robin.ito@googlemail.com"),
            (&a.member, "r.ito@example.com"),
            (&a.ended, "robinito+home@gmail.com"),
            (&b.ended, "elsewhere@gmail.com"),
        ] {
            let id = member.membership;
            let set = format!("UPDATE memberships SET address = '{address}' WHERE id = '{id}'");
            fixture.database.run(set).await;
        }
        let had = async |address: &str| {
            let left = store.who_left(&by, address).await.unwrap();
            left.map(|left| (left.who.id, left.address))
        };
        let (member, ended) = (a.member.membership, a.ended.membership);
        let is = |who, address: &str| Some((who, address.to_owned()));
        let home = "robinito+home@gmail.com";
        // One is still here, and the other left.
        assert_eq!(had("robinito@gmail.com").await, is(ended, home));
        assert_eq!(had("r.ito@example.com").await, None);
        let gone = store.end_membership(&by, member, now()).await;
        gone.unwrap();
        let old = "robin.ito@googlemail.com";
        assert_eq!(had("robinito@gmail.com").await, is(member, old));
        assert_eq!(had("RobinIto+home@gmail.com").await, is(ended, home));
        assert_eq!(
            had("r.ito+x@example.com").await,
            is(member, "r.ito@example.com")
        );
        for other in [
            "elsewhere@gmail.com",
            "rito@example.com",
            "robinito@example.com",
        ] {
            assert_eq!(had(other).await, None, "{other}");
        }
    }

    /// Refusal R58: an admin's invitation from before somebody was ended does not take them in as somebody new either,
    /// by an address that they have shown or one that they had here before. One that was made since does.
    #[tokio::test]
    async fn an_invitation_from_before_the_end_takes_nobody_in_as_somebody_new() {
        for has_shown in [true, false] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let by = inside(store, a, &a.admin).await;
            let (address, member) = ("robin.home@example.com", &a.member);
            let had = if has_shown {
                format!(
                    "INSERT INTO person_emails (id, person_id, address, verified_at)
                    VALUES (gen_random_uuid(), '{}', '{address}', now())",
                    member.person.as_uuid()
                )
            } else {
                let becomes = |address: &str| {
                    format!(
                        "UPDATE memberships SET address = '{address}' WHERE id = '{}'",
                        member.membership
                    )
                };
                format!("{}; {}", becomes(address), becomes("member@example.com"))
            };
            fixture.database.run(had).await;
            invite(store, &by, &new(address, hash(1))).await;
            let ended = store.end_membership(&by, member.membership, now()).await;
            ended.unwrap();
            let other = full(store, &fixture.b.admin).await;
            let joined = joins(store, hash(1), &other, None).await;
            assert_eq!(joined, Ok(Accepted::LinkOver), "{has_shown}");
            let joined = store.join_as_new(hash(1), &person(), now()).await;
            assert_eq!(joined, Ok(Accepted::LinkOver), "{has_shown}");

            let id = "SELECT id FROM invitations WHERE address = 'robin.home@example.com'";
            let id = fixture.database.value(id).await.parse().unwrap();
            let again = new(address, hash(2)).link;
            let sent = store.invite_again(&by, InvitationId::from_uuid(id), &again, now());
            sent.await.unwrap();
            let joined = store.join_as_new(hash(2), &person(), now()).await;
            assert_eq!(joined, Ok(Accepted::Joined), "{has_shown}");
        }
    }

    fn tests_new(number: u8) -> NewInvitation {
        new(&format!("sam-{number}@example.com"), hash(number))
    }

    fn tests_hand() -> NewInvitation {
        new("hand@example.com", hash(4))
    }

    #[tokio::test]
    async fn an_invitation_goes_weeks_after_its_time() {
        let fixture = Fixture::create().await;
        let count = "SELECT count(*) FROM invitations";
        let old = "SET session_replication_role = replica;
            UPDATE invitations SET expires_at = now() - interval ";
        for (age, left) in [("20 days", "2"), ("22 days", "0")] {
            fixture.database.run(format!("{old}'{age}'")).await;
            fixture.store.remove_expired().await.unwrap();
            assert_eq!(fixture.database.value(count).await, left, "{age}");
        }
    }

    #[tokio::test]
    async fn an_organization_is_made_for_its_first_owner_whoever_they_are() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        // One is somebody already, and the other nobody. Both answers are the same.
        for (number, owner) in [(1, "nobody@example.com"), (2, "admin-b@example.com")] {
            let by = Acting::operator(OrganizationId::new());
            let new = NewOrganization {
                title: format!("Northwind Dental {number}"),
                name: None,
                owner: owner.to_owned(),
            };
            let link = by_hand(hash(number));
            let made = store.create_organization(&by, &new, &link, now()).await;
            let (organization, invitation) = made.unwrap();
            assert_eq!(organization.name, format!("northwind-dental-{number}"));
            assert_eq!(invitation.role, Role::Owner);
            assert_eq!(invitation.sending, Sending::ByHand);
            let says = store.invited(hash(number), now()).await.unwrap().unwrap();
            assert_eq!((&*says.to, says.is_known), (&*new.title, false));
            let (by, link) = (Acting::operator(OrganizationId::new()), by_hand(hash(9)));
            let taken = store.create_organization(&by, &new, &link, now()).await;
            assert_eq!(taken, Err(Error::Taken(Taken::Name)));
            if number == 1 {
                let joined = store.join_as_new(hash(1), &person(), now()).await;
                assert_eq!(joined, Ok(Accepted::Joined));
            } else {
                let owner = full(store, &fixture.b.admin).await;
                let joined = joins(store, hash(2), &owner, None).await;
                assert_eq!(joined, Ok(Accepted::Joined));
                let inside = decide_inside(
                    store,
                    owner.person(),
                    organization.id,
                    fixture.b.admin.session,
                    now(),
                );
                assert_eq!(inside.await.unwrap().unwrap().role(), Role::Owner);
            }
        }
        // Nobody but whoever is at the machine.
        let admin = inside(store, &fixture.a, &fixture.a.admin).await;
        let new = NewOrganization {
            title: "Another".to_owned(),
            name: None,
            owner: "a@example.com".to_owned(),
        };
        let link = by_hand(hash(8));
        let refused = store.create_organization(&admin, &new, &link, now()).await;
        assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::Permission)));
    }

    #[tokio::test]
    async fn no_admin_leads_the_operator_to_somebody_of_another_organization() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let show = async |membership: MembershipId, address: &str| {
            let sql = format!(
                "UPDATE memberships SET address = '{address}' WHERE id = '{}'",
                membership.as_uuid()
            );
            fixture.database.run(sql).await;
        };
        let vouch = async |address: &str, organization: Option<&str>| {
            let done = store.vouch(address, organization, true, now()).await;
            done.unwrap()
        };
        // They belong to both, and never gave it.
        let theirs = "admins-own@example.com";
        show(a.shared.membership, theirs).await;
        for organization in [None, Some("org-a"), Some("org-b")] {
            let Vouched::OnlyShown(all) = vouch(theirs, organization).await else {
                panic!("{organization:?}")
            };
            let [one] = all.as_slice() else {
                panic!("{all:?}")
            };
            assert_eq!(one.organizations, ["org-a", "org-b"]);
            assert_eq!(
                (one.shown_by.as_slice(), one.gave_it),
                (&["org-a".to_owned()][..], false)
            );
        }
        assert_eq!(verified(&fixture, theirs).await, "nobody");
        // Nor do they stand in the way of somebody who can be vouched for.
        show(a.member.membership, theirs).await;
        let Vouched::Now(one, _) = vouch(theirs, None).await else {
            panic!("the member belongs nowhere else")
        };
        assert_eq!(one.organizations, ["org-a"]);

        // To have been vouched for once is not to have given it, when they belong elsewhere since.
        store
            .take_back_address(theirs, now())
            .await
            .unwrap()
            .unwrap();
        sign_in_again(&fixture).await;
        show(a.shared.membership, "shared@example.com").await;
        let by = inside(store, b, &b.admin).await;
        invite(store, &by, &new("work@example.com", hash(1))).await;
        let member = full(store, &a.member).await;
        let joined = joins(store, hash(1), &member, None).await;
        assert_eq!(joined, Ok(Accepted::Joined));
        let again = vouch(theirs, None).await;
        assert!(matches!(again, Vouched::OnlyShown(_)), "{again:?}");
        // What they accepted an invitation to they gave. Only the organization hears of it which shows it and to
        // which they said so by joining: the other would learn of one more address.
        let Vouched::Now(one, _) = vouch("work@example.com", None).await else {
            panic!("they accepted it")
        };
        assert!(one.gave_it);
        let log = "SELECT string_agg(o.name, ' ' ORDER BY l.id) FROM audit_log l
            JOIN organizations o ON o.id = l.organization_id WHERE l.kind = 'address_vouched'";
        assert_eq!(fixture.database.value(log).await, "org-b");
        let others = "SELECT count(*) || ' ' || count(organization_id) FROM audit_log
            WHERE kind = 'address_vouched' AND actor = 'operator'";
        assert_eq!(fixture.database.value(others).await, "2 1");
        // An address that only an organization showed counts as given once they accept an invitation to it.
        let given = store.as_person(a.member.person, |mut own| async move {
            own.gives(theirs).await?;
            Ok((own, ()))
        });
        given.await.unwrap();
        assert!(matches!(vouch(theirs, None).await, Vouched::Now(..)));
    }

    /// As if everybody had, whose sessions were ended.
    async fn sign_in_again(fixture: &Fixture) {
        let back = "SET session_replication_role = replica; UPDATE sessions SET revoked_at = NULL";
        fixture.database.run(back).await;
    }

    /// An admin can have had any address verified for them, whatever they gave themselves. So what they do
    /// not keep stops counting, wherever they come from.
    #[tokio::test]
    async fn an_address_that_they_do_not_keep_stops_counting_when_they_join_another_organization() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by_a, by_b) = (
            inside(store, a, &a.admin).await,
            inside(store, b, &b.admin).await,
        );
        let person = a.member.person;
        // Given or not, as by a letter that was passed on, or by the operator's word.
        let counts = async |address: &str, given: bool| {
            let sql = format!(
                "DELETE FROM person_emails WHERE person_id = '{0}' AND address = '{address}';
                INSERT INTO person_emails (id, person_id, address, verified_at, given)
                    VALUES (uuidv7(), '{0}', '{address}', now(), {given})",
                person.as_uuid()
            );
            fixture.database.run(sql).await;
        };
        let asks = async |number: u8| {
            let member = full(store, &a.member).await;
            let joins = asked(store, hash(number), &member).await;
            addresses(&joins).join(" ")
        };
        // They keep the addresses that are named, and all else.
        let join = async |number: u8, keeps: &[&str]| {
            let member = full(store, &a.member).await;
            let joins = asked(store, hash(number), &member).await;
            let keeps = ticks(&joins, |one| match one {
                Opens::Address { address, .. } => keeps.contains(&&**address),
                _ => true,
            });
            let none = NameParts::default();
            let joined = store
                .join(hash(number), &member, &keeps, None, &none, now())
                .await;
            assert_eq!(joined, Ok(Accepted::Joined));
        };
        let log = async || {
            let sql = "SELECT coalesce(string_agg(concat_ws(' ', coalesce(o.name, 'own'), l.actor,
                    l.details ->> 'address'), ', ' ORDER BY o.name NULLS FIRST, l.id), '')
                FROM audit_log l LEFT JOIN organizations o ON o.id = l.organization_id
                WHERE l.kind = 'address_given_up'";
            fixture.database.value(sql).await
        };

        counts("admins-own@example.com", true).await;
        let show = "UPDATE memberships SET address = 'admins-own@example.com' WHERE id = ";
        let show = format!("{show}'{}'", a.member.membership);
        fixture.database.run(show).await;
        for (number, address) in [(1, "work@example.com"), (2, "Admins-Own@example.com")] {
            invite(store, &by_b, &new(address, hash(number))).await;
        }
        let both = ["member-a@example.com", "admins-own@example.com"];
        assert_eq!(asks(1).await, both.join(" "));
        // To accept an invitation to that very address is to say that it is theirs.
        assert_eq!(asks(2).await, both[0]);
        join(1, &both[..1]).await;
        assert_eq!(verified(&fixture, "admins-own@example.com").await, "false");
        assert_eq!(verified(&fixture, "member-a@example.com").await, "true");
        // It counted in both. The one that shows it is told so only if they had said there that it is theirs: that
        // it was shown to be is not for its admins.
        assert_eq!(log().await, "own person admins-own@example.com");
        // Before the operator's word brings it back at an admin's wish, they read that it was given up.
        let again = store.vouch("admins-own@example.com", None, false, now());
        let Ok(Vouched::Would(one, None)) = again.await else {
            panic!("it came from them once")
        };
        assert!(one.gave_it_up_at.is_some() && !one.gave_it);
        // They are not in the way of somebody whose it is.
        let show = "UPDATE memberships SET address = 'admins-own@example.com' WHERE id = ";
        let show = format!("{show}'{}'", a.admin.membership);
        fixture.database.run(show).await;
        let of_admin = store.vouch("admins-own@example.com", None, false, now());
        let Ok(Vouched::Would(one, None)) = of_admin.await else {
            panic!("the admin belongs nowhere else")
        };
        assert_eq!(one.gave_it_up_at, None);
        let back = "UPDATE memberships SET address = 'admin-a@example.com' WHERE id = ";
        let back = format!("{back}'{}'", a.admin.membership);
        fixture.database.run(back).await;

        // They leave the first, the second does the same, and they come back to the first beside it.
        let ended = store.end_membership(&by_a, a.member.membership, now());
        ended.await.unwrap();
        let of_b = format!(
            "SELECT id FROM memberships WHERE ended_at IS NULL AND person_id = '{}'
                AND organization_id = '{}'",
            person.as_uuid(),
            b.organization
        );
        let of_b = fixture.database.value(of_b).await.parse().unwrap();
        let of_b = MembershipId::from_uuid(of_b);
        fixture.joined_with(of_b, "others-own@example.com").await;
        counts("others-own@example.com", false).await;
        invite(store, &by_a, &new("back@example.com", hash(3))).await;
        assert_eq!(asks(3).await, "member-a@example.com others-own@example.com");
        join(3, &both[..1]).await;
        assert_eq!(verified(&fixture, "others-own@example.com").await, "false");
        let written = "own person admins-own@example.com, own person others-own@example.com, \
            org-b person others-own@example.com";
        assert_eq!(log().await, written);

        // Nor is it taken along by somebody who has left the one and then joins the other.
        let ended = store.end_membership(&by_b, of_b, now());
        ended.await.unwrap();
        counts("admins-own@example.com", true).await;
        let ended = store.end_membership(&by_a, a.member.membership, now());
        ended.await.unwrap();
        // As if they had signed in again, which they can.
        sign_in_again(&fixture).await;
        invite(store, &by_b, &new("work@example.com", hash(4))).await;
        assert_eq!(asks(4).await, both.join(" "));
        join(4, &[]).await;
        for address in both {
            assert_eq!(verified(&fixture, address).await, "false");
        }
    }

    /// Whoever got in as them can have made a passkey, set a password or shown an address, and nothing tells
    /// theirs from another's. So all that they did not show in this sign-in is asked about, what is not theirs
    /// stops working, and what the page did not show them holds them up.
    #[tokio::test]
    async fn whoever_joins_says_what_of_all_that_lets_somebody_in_is_theirs() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, b, &b.admin).await;
        invite(store, &by, &new("work@example.com", hash(1))).await;
        let person = a.member.person;
        let id = person.as_uuid();
        let run = async |sql: &str| {
            fixture
                .database
                .run(sql.replace("$1", &format!("'{id}'")))
                .await
        };
        run("DELETE FROM passwords WHERE person_id = $1;
            DELETE FROM second_steps WHERE person_id = $1;
            DELETE FROM person_emails WHERE person_id = $1;
            UPDATE outside_people SET login_id = NULL WHERE person_id = $1;
            UPDATE passkeys SET credential_id = 'theirs' WHERE person_id = $1")
        .await;
        let shown = JustShown::with(SignedInBy::Passkey, MeansVersion::default(), b"theirs");
        let session = store.start_session(person, shown, hash(90), now()).await;
        let session = session.unwrap().unwrap();
        let member = decide_fully_signed_in(store, person, session, now()).await;
        let member = member.unwrap().unwrap();
        let kinds = async || {
            let joins = asked(store, hash(1), &member).await;
            let kind = |one: &Opens| one.key().split('-').next().unwrap().to_owned();
            joins.opens.iter().map(kind).collect::<Vec<_>>().join(" ")
        };
        // With one passkey and nothing else there is nothing to ask.
        assert_eq!(kinds().await, "");

        // Each comes while the page is open, and holds them up until they have seen it.
        let mut seen = asked(store, hash(1), &member).await;
        let add_passkey = "INSERT INTO passkeys
                (id, person_id, passkey_domain, credential_id, credential, name)
            VALUES (uuidv7(), $1, 'login.example.com', 'another', '{}', 'another')";
        let set_password = "INSERT INTO passwords VALUES ($1, 'hash', now())";
        let set_up_step = "INSERT INTO second_steps
                (id, person_id, kind, sealed, confirmed_at, created_at)
            VALUES (uuidv7(), $1, 'totp', 'sealed', '2026-05-01', '2026-05-01');
            INSERT INTO second_steps (id, person_id, kind, code_hash, created_at)
            VALUES (uuidv7(), $1, 'recovery_code', pg_catalog.sha256('one'::bytea), '2026-05-01')";
        let change_codes = "UPDATE second_steps SET created_at = '2026-06-01'
            WHERE person_id = $1 AND kind = 'recovery_code'";
        let show_address = "INSERT INTO person_emails (id, person_id, address, verified_at, given)
            VALUES (uuidv7(), $1, 'late@example.com', now(), true)";
        let change_password = "UPDATE passwords SET changed_at = now() WHERE person_id = $1";
        let connect_account = "UPDATE outside_people p SET connected_at = now(), login_id = (
                SELECT id FROM outside_logins l WHERE l.organization_id = p.organization_id LIMIT 1)
            WHERE person_id = $1";
        for (happens, asks) in [
            (add_passkey, "passkey"),
            (set_password, "passkey password"),
            (change_password, "passkey password"),
            (set_up_step, "passkey password step"),
            (change_codes, "passkey password step"),
            (show_address, "passkey password step address"),
            (connect_account, "passkey password step address account"),
            // Taken off and connected again it is another one.
            (connect_account, "passkey password step address account"),
        ] {
            run(happens).await;
            let keeps = ticks(&seen, |_| true);
            let parts = NameParts::default();
            let joined = store
                .join(hash(1), &member, &keeps, None, &parts, now())
                .await;
            assert_eq!(joined, Ok(Accepted::Unseen), "{happens}");
            assert_eq!(kinds().await, asks);
            seen = asked(store, hash(1), &member).await;
        }
        assert_eq!(members(&fixture, b).await, "", "nothing was done");

        // None of it is theirs, and whoever is in with it is out.
        let elsewhere = store.start_session(person, SignedInBy::Password, hash(91), now());
        elsewhere.await.unwrap().unwrap();
        // What is another person's makes no difference.
        let mut none = ticks(&seen, |_| false);
        none.mine.insert(format!("address-{}", Uuid::now_v7()));
        let parts = NameParts::default();
        let joined = store
            .join(hash(1), &member, &none, None, &parts, now())
            .await;
        assert_eq!(joined, Ok(Accepted::Joined));
        let left ="SELECT concat_ws(' ', (SELECT string_agg(name, ',') FROM passkeys WHERE person_id = $1),
                (SELECT count(*) FROM passwords WHERE person_id = $1),
                (SELECT count(*) FROM second_steps WHERE person_id = $1),
                (SELECT count(verified_at) FROM person_emails WHERE person_id = $1),
                (SELECT count(login_id) FROM outside_people WHERE person_id = $1),
                (SELECT string_agg(id::text, ',') FROM sessions
                    WHERE person_id = $1 AND revoked_at IS NULL))";
        let left = left.replace("$1", &format!("'{id}'"));
        let left = fixture.database.value(left).await;
        assert!(
            left.ends_with(&format!(" 0 0 0 0 {}", session.as_uuid())),
            "{left}"
        );
        assert!(!left.contains("another"), "{left}");
        let log = "SELECT string_agg(kind, ' ' ORDER BY kind)
            FROM (SELECT DISTINCT kind FROM audit_log
                WHERE kind LIKE '%removed' OR kind IN ('address_given_up', 'outside_login_disconnected')) l";
        assert_eq!(
            fixture.database.value(log).await,
            "address_given_up outside_login_disconnected passkey_removed password_removed recovery_codes_removed second_step_removed"
        );
    }

    /// Refusal R60: what they did not say is theirs is gone, also for whoever is on their way back with it.
    #[tokio::test]
    async fn nobody_comes_in_by_an_account_that_they_did_not_say_is_theirs() {
        use crate::outside_people::tests::{comes_as_it_goes, connects};

        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        fixture.database.run("DELETE FROM outside_people").await;
        let done = connects(store, &a.member, a.outside, "0042").await;
        assert_eq!(done, hallkeep_core::Connected::Done);
        let by = inside(store, b, &b.admin).await;
        invite(store, &by, &new("work@example.com", hash(1))).await;
        let member = decide_fully_signed_in(store, a.member.person, a.member.session, now()).await;
        let member = member.unwrap().unwrap();
        let joins = asked(store, hash(1), &member).await;
        let keeps = ticks(&joins, |one| !matches!(one, Opens::Account(_)));
        comes_as_it_goes(&fixture, a.outside, "0042", async {
            let parts = NameParts::default();
            let joined = store.join(hash(1), &member, &keeps, None, &parts, now());
            assert_eq!(joined.await, Ok(Accepted::Joined));
        })
        .await;
    }

    /// And what is theirs stays, each by itself.
    #[tokio::test]
    async fn only_what_they_did_not_say_is_theirs_stops_working_when_they_join() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, b, &b.admin).await;
        let person = a.member.person;
        let id = person.as_uuid();
        let run = async |sql: &str| {
            fixture
                .database
                .run(sql.replace("$1", &format!("'{id}'")))
                .await
        };
        run("DELETE FROM second_steps WHERE person_id = $1;
            DELETE FROM person_emails WHERE person_id = $1;
            INSERT INTO passwords VALUES ($1, 'hash', '2026-05-01')
                ON CONFLICT (person_id) DO UPDATE SET changed_at = '2026-05-01';
            INSERT INTO second_steps (id, person_id, kind, sealed, confirmed_at)
                VALUES (uuidv7(), $1, 'totp', 'sealed', '2026-05-01');
            INSERT INTO second_steps (id, person_id, kind, code_hash, created_at)
                VALUES (uuidv7(), $1, 'recovery_code', pg_catalog.sha256('one'::bytea), '2026-06-01');
            INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (uuidv7(), $1, 'own@example.com', now())")
        .await;
        let what_is_left =
            "SELECT concat_ws(' ', (SELECT count(*) FROM passkeys WHERE person_id = $1),
                (SELECT count(*) FROM passwords WHERE person_id = $1),
                (SELECT string_agg(kind, ',' ORDER BY kind) FROM second_steps WHERE person_id = $1),
                (SELECT count(verified_at) FROM person_emails WHERE person_id = $1))";
        let what_is_left = what_is_left.replace("$1", &format!("'{id}'"));
        let what_is_left = async || fixture.database.value(&*what_is_left).await;
        assert_eq!(what_is_left().await, "1 1 recovery_code,totp 1");
        // Their password, the digits and nothing else are shown, and each time one thing is not theirs.
        let cases = [
            ("nothing", "1 1 recovery_code,totp 1"),
            ("codes", "1 1 totp 1"),
            ("passkey", "0 1 totp 1"),
            ("address", "1 1 totp 0"),
        ];
        for (number, (what, left)) in (1..).zip(cases) {
            invite(store, &by, &new("work@example.com", hash(number))).await;
            let password = fixture.shown(person, SignedInBy::Password).await;
            let password = store.start_session(person, password, hash(90 + number), now());
            let session = password.await.unwrap().unwrap();
            let digits = Proven::SecondStep(SecondStep::Totp);
            let digits = fixture.shown(person, digits).await;
            let whole = store.step_up(person, session, digits, hash(100 + number), now());
            let session = whole.await.unwrap().unwrap();
            let member = decide_fully_signed_in(store, person, session, now()).await;
            let member = member.unwrap().unwrap();
            let joins = asked(store, hash(number), &member).await;
            let shown =
                |one: &Opens| matches!(one, Opens::Password { .. } | Opens::SecondStep { .. });
            assert!(!joins.opens.iter().any(shown), "{what}");
            let keeps = ticks(&joins, |one| !one.key().starts_with(what));
            let makes_one = joins.needs_passkey(&keeps);
            assert_eq!(makes_one, what == "address", "{what}");
            let passkey = passkey(Uuid::now_v7());
            let with = makes_one.then_some(&passkey);
            let none = NameParts::default();
            let joined = store
                .join(hash(number), &member, &keeps, with, &none, now())
                .await;
            assert_eq!(joined, Ok(Accepted::Joined), "{what}");
            // Where nothing was left, there is the one that they made to join.
            assert_eq!(what_is_left().await, left, "{what}");
            let ends = format!(
                "UPDATE memberships SET ended_at = now() WHERE person_id = '{id}'
                AND organization_id = '{}'",
                b.organization
            );
            fixture.database.run(ends).await;
        }
        // The codes are in the log by themselves, once and with the reason.
        let log = "SELECT string_agg(concat_ws(' ', kind, details ->> 'why'), ', ' ORDER BY id)
            FROM audit_log WHERE kind LIKE '%removed' AND person_id IS NOT NULL";
        assert_eq!(
            fixture.database.value(log).await,
            "recovery_codes_removed joined, passkey_removed"
        );
    }

    /// What somebody got in with can be gone by the time that they join, and then nothing asks about it. So
    /// all that was begun as them is over, though they say that all of it is theirs.
    #[tokio::test]
    async fn nothing_that_was_begun_goes_on_once_they_join() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, b, &b.admin).await;
        invite(store, &by, &new("work@example.com", hash(1))).await;
        let person = a.member.person;
        let id = person.as_uuid();
        let start = async |cookie| {
            let started = store.start_session(person, SignedInBy::Passkey, hash(cookie), now());
            started.await.unwrap().unwrap()
        };
        let before = fixture.shown(person, ()).await.version;
        let (here, elsewhere) = (start(90).await, start(91).await);
        let member = async |session| {
            let member = decide_fully_signed_in(store, person, session, now()).await;
            member.unwrap()
        };
        let begin = MeansChange::BeginTotp {
            id: Uuid::now_v7(),
            sealed: vec![1],
        };
        let there = member(elsewhere).await.unwrap();
        let begun = store.change_means(&there, &begin, now()).await;
        assert!(matches!(begun, Ok(Changed::Done(_))), "{begun:?}");
        let link = format!(
            "DELETE FROM recovery_links WHERE person_id = '{id}';
            INSERT INTO recovery_links (person_id, token_hash, expires_at)
            VALUES ('{id}', pg_catalog.sha256('link'::bytea), now() + interval '1 hour')"
        );
        fixture.database.run(link).await;
        let open = format!(
            "SELECT concat_ws(' ',
                (SELECT count(*) FROM sessions WHERE person_id = '{id}' AND revoked_at IS NULL
                    AND id <> '{}'),
                (SELECT count(*) FROM second_steps WHERE person_id = '{id}' AND confirmed_at IS NULL
                    AND kind = 'totp' AND session_id IS NOT NULL),
                (SELECT count(*) FROM recovery_links WHERE person_id = '{id}' AND used_at IS NULL),
                (SELECT count(*) FROM audit_log WHERE person_id = '{id}'
                    AND kind = 'signed_out_elsewhere'))",
            here.as_uuid()
        );
        let open = async || fixture.database.value(&*open).await;
        // The one of the fixture is open as well.
        assert_eq!(open().await, "2 1 1 0");

        let joins = async |link, session| {
            let member = member(session).await.unwrap();
            let joins = asked(store, link, &member).await;
            let keeps = ticks(&joins, |_| true);
            let none = NameParts::default();
            let joined = store.join(link, &member, &keeps, None, &none, now()).await;
            assert_eq!(joined, Ok(Accepted::Joined));
            joins.signed_in_elsewhere
        };
        assert!(joins(hash(1), here).await);
        assert_eq!(open().await, "0 0 0 1");
        assert_eq!(store.session(hash(91), now()).await, Ok(None));
        assert!(store.session(hash(90), now()).await.unwrap().is_some());
        // Nor does it open an app, or take on anything more.
        assert!(member(elsewhere).await.is_err());
        let app = decide_access(store, person, a.app, None, elsewhere, now()).await;
        assert!(!matches!(app.unwrap(), Decision::Granted(_)));
        let digits = Proven::SecondStep(SecondStep::Totp);
        let more = store.step_up(person, elsewhere, digits, hash(92), now());
        assert_eq!(more.await, Ok(None));
        // Whoever was halfway in stays out, whatever they showed.
        for by in [
            SignedInBy::Passkey,
            SignedInBy::Password,
            SignedInBy::EmailCode,
        ] {
            let late = JustShown::new(by, before);
            let late = store.start_session(person, late, hash(93), now());
            assert!(late.await.unwrap().is_err(), "{by:?}");
        }
        let late = JustShown::new(digits, before);
        let late = store.step_up(person, here, late, hash(94), now());
        assert_eq!(late.await, Ok(None));

        // Where nobody is signed in elsewhere there is nothing to tell. One that ran out is none.
        let ends = format!(
            "UPDATE memberships SET ended_at = now() WHERE person_id = '{id}'
                AND organization_id = '{}';
            INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                VALUES (uuidv7(), '{id}', pg_catalog.sha256('over'::bytea), now() - interval '1 hour')",
            b.organization
        );
        fixture.database.run(ends).await;
        invite(store, &by, &new("work@example.com", hash(3))).await;
        assert!(!joins(hash(3), here).await);
        assert_eq!(open().await, "0 0 0 1");
    }

    /// A session goes on for days, and what was shown at its beginning says nothing of who is there now.
    #[tokio::test]
    async fn what_was_shown_before_this_sign_in_is_asked_about() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, b, &b.admin).await;
        invite(store, &by, &new("work@example.com", hash(1))).await;
        let person = a.member.person;
        let set = format!(
            "DELETE FROM passwords WHERE person_id = '{0}';
            INSERT INTO passwords VALUES ('{0}', 'hash', '2026-05-01')",
            person.as_uuid()
        );
        fixture.database.run(set).await;
        let before = now() - Duration::hours(9);
        let session = store.start_session(person, SignedInBy::Password, hash(90), before);
        let session = session.await.unwrap().unwrap();
        let passkey = Proven::SignIn(SignedInBy::Passkey);
        let session = store.step_up(person, session, passkey, hash(91), now());
        let session = session.await.unwrap().unwrap();
        let member = decide_fully_signed_in(store, person, session, now()).await;
        let joins = asked(store, hash(1), &member.unwrap().unwrap()).await;
        let is_password = |one: &Opens| matches!(one, Opens::Password { .. });
        assert!(joins.opens.iter().any(is_password), "{joins:?}");
    }

    /// Between the look and the lock they say that the address is not theirs. Whoever vouches has not read
    /// that, so it does not count yet.
    #[tokio::test]
    async fn the_operators_word_does_not_count_when_they_give_the_address_up_meanwhile() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let person = fixture.a.member.person.as_uuid();
        let prepare = format!(
            "INSERT INTO person_emails (id, person_id, address, given)
            VALUES (uuidv7(), '{person}', 'robin@example.com', true)"
        );
        fixture.database.run(prepare).await;
        let mut other = fixture.database.superuser().await;
        let hold = format!("BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('{person}', 0))");
        other.execute(AssertSqlSafe(hold)).await.unwrap();
        let vouches = store.vouch("robin@example.com", None, true, now());
        let gives_up = async {
            fixture.database.until_one_waits().await;
            let sql = "UPDATE person_emails SET given = false, given_up_at = now()
                WHERE address = 'robin@example.com'; COMMIT";
            other.execute(sql).await.unwrap();
        };
        let (vouched, ()) = tokio::join!(vouches, gives_up);
        let Ok(Vouched::Would(one, None)) = vouched else {
            panic!("{vouched:?}");
        };
        assert!(one.gave_it_up_at.is_some());
        assert_eq!(verified(&fixture, "robin@example.com").await, "false");
        // Now they have read it.
        let vouched = store.vouch("robin@example.com", None, true, now()).await;
        assert!(matches!(vouched, Ok(Vouched::Now(..))), "{vouched:?}");
        assert_eq!(verified(&fixture, "robin@example.com").await, "true");
    }

    /// Between the look at whose an address is and the lock, they join another organization. Then they keep it.
    /// Or whoever runs the machine takes it back from them, and it is free.
    #[tokio::test]
    async fn whose_an_address_is_when_somebody_new_gets_the_lock_is_what_counts() {
        for joins_elsewhere in [true, false] {
            an_address_is_looked_at_again(joins_elsewhere).await;
        }
    }

    async fn an_address_is_looked_at_again(they_join: bool) {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let link = |number| NewInvitation {
            link: by_mail(hash(number), a.organization, MailRoute::Installation),
            ..new("robin@example.com", hash(number))
        };
        invite(store, &by, &link(1)).await;
        let robin = person();
        let joined = store.join_as_new(hash(1), &robin, now()).await;
        assert_eq!(joined, Ok(Accepted::Joined));
        let (robin, id) = (robin.id, robin.id.as_uuid());
        let leave = format!("UPDATE memberships SET ended_at = now() WHERE person_id = '{id}'");
        fixture.database.run(leave).await;
        invite(store, &by, &link(2)).await;

        let mut other = fixture.database.superuser().await;
        let hold = format!("BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('{id}', 0))");
        other.execute(AssertSqlSafe(hold)).await.unwrap();
        let new = person();
        let joins = store.join_as_new(hash(2), &new, now());
        let meanwhile = async {
            fixture.database.until_one_waits().await;
            let change = if they_join {
                format!(
                    "INSERT INTO memberships (id, organization_id, person_id, name, address)
                        VALUES (uuidv7(), '{}', '{id}', 'Robin Vega', 'work@example.com')",
                    b.organization
                )
            } else {
                format!("UPDATE person_emails SET verified_at = NULL WHERE person_id = '{id}'")
            };
            let change = format!("{change}; COMMIT");
            other.execute(AssertSqlSafe(change)).await.unwrap();
        };
        let new_one = new.id;
        let (joined, ()) = tokio::join!(joins, meanwhile);
        let (answer, whose) = if they_join {
            (Accepted::IsKnown, robin)
        } else {
            (Accepted::Joined, new_one)
        };
        assert_eq!(joined, Ok(answer));
        let is = fixture.person_at("robin@example.com").await;
        assert_eq!(is, Ok(Some(whose)));
    }

    /// The operator is told whose it was. Between that look and the lock it goes over to somebody else, who
    /// belongs nowhere either, and of whom they were told nothing.
    #[tokio::test]
    async fn the_operators_word_takes_an_address_only_from_whom_they_were_told() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let people = [&fixture.b.member, &fixture.b.admin].map(|one| one.person.as_uuid());
        let [first, second] = people;
        let prepare = format!(
            "UPDATE memberships SET ended_at = now() WHERE person_id IN ('{first}', '{second}');
            INSERT INTO person_emails (id, person_id, address, verified_at) VALUES
                (uuidv7(), '{first}', 'robin@example.com', now()),
                (uuidv7(), '{second}', 'robin@example.com', NULL),
                (uuidv7(), '{}', 'robin@example.com', NULL)",
            a.member.person.as_uuid()
        );
        fixture.database.run(prepare).await;
        fixture
            .database
            .run("UPDATE person_emails SET given = true WHERE address = 'robin@example.com'")
            .await;
        let mut other = fixture.database.superuser().await;
        let hold = format!("BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('{first}', 0))");
        other.execute(AssertSqlSafe(hold)).await.unwrap();
        let vouches = store.vouch("robin@example.com", Some("org-a"), true, now());
        let goes_over = async {
            fixture.database.until_one_waits().await;
            let sql = format!(
                "UPDATE person_emails SET verified_at = NULL
                    WHERE address = 'robin@example.com' AND person_id = '{first}';
                UPDATE person_emails SET verified_at = now()
                    WHERE address = 'robin@example.com' AND person_id = '{second}'; COMMIT"
            );
            other.execute(AssertSqlSafe(sql)).await.unwrap();
        };
        let (vouched, ()) = tokio::join!(vouches, goes_over);
        assert_eq!(vouched, Ok(Vouched::Another));
        let is = fixture.person_at("robin@example.com").await;
        assert_eq!(is, Ok(Some(PersonId::from_uuid(second))));

        // Told of the second, it is theirs to say. But not while they are disabled, as with an invitation.
        let disabled = async |to: &str| {
            let sql = format!("UPDATE people SET disabled_at = {to} WHERE id = '{second}'");
            fixture.database.run(sql).await;
        };
        disabled("now()").await;
        for is_sure in [false, true] {
            let vouched = store.vouch("robin@example.com", Some("org-a"), is_sure, now());
            assert!(
                matches!(vouched.await, Ok(Vouched::Disabled(_))),
                "{is_sure}"
            );
        }
        assert_eq!(fixture.person_at("robin@example.com").await, is);
        disabled("NULL").await;
        let vouched = store.vouch("robin@example.com", Some("org-a"), true, now());
        assert!(matches!(vouched.await, Ok(Vouched::Now(_, Some(_)))));
    }

    /// Whoever typed the code read the mailbox while the address was the first one's. A moment later it is
    /// the second one's, whom they are not.
    #[tokio::test]
    async fn a_code_that_was_typed_before_an_address_goes_over_signs_nobody_in() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let (first, second) = (fixture.b.member.person, fixture.a.member.person);
        let at = "robin@example.com";
        let prepare = format!(
            "UPDATE memberships SET ended_at = now() WHERE person_id = '{0}';
            INSERT INTO person_emails (id, person_id, address, verified_at, given) VALUES
                (uuidv7(), '{0}', '{at}', now(), true), (uuidv7(), '{1}', '{at}', NULL, true)",
            first.as_uuid(),
            second.as_uuid()
        );
        fixture.database.run(prepare).await;
        let (id, browser) = (Uuid::now_v7(), [1; 32]);
        let code = MailedCode {
            id,
            browser,
            address: at.to_owned(),
            purpose: CodeFor::SignIn,
            person: None,
            app: None,
            account: None,
            sealed: vec![1],
        };
        let job = NewJob {
            id: JobId::new(),
            whose: Whose::Nobody,
            app: None,
            key: id.to_string(),
            work: Work::SendCode {
                code: id,
                signs_up: false,
            },
            sealed: None,
        };
        store.keep_code(&code, &job, None, now()).await.unwrap();
        let tried = store.try_code(id, browser, CodeFor::SignIn, now()).await;
        assert!(tried.unwrap().is_some());
        let used = store.use_code(id, now()).await.unwrap().unwrap();
        let vouched = store.vouch(at, Some("org-a"), true, now()).await;
        assert!(matches!(vouched, Ok(Vouched::Now(_, Some(_)))));
        assert_eq!(fixture.person_at(at).await, Ok(Some(second)));
        let (who, version) = used.whose.unwrap();
        assert_eq!(who, first);
        let by = JustShown::new(SignedInBy::EmailCode, version);
        let late = store.start_session(who, by, hash(5), now()).await;
        assert_eq!(late, Ok(Err(SignInRefusal::EmailCodeWrong)));
    }

    /// Somebody new joins with a password only by a letter that shows whose the address is.
    #[tokio::test]
    async fn a_link_that_was_passed_on_lets_nobody_in_with_a_password() {
        use hallkeep_core::Means;
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let rules = async |methods: &str| {
            let set = format!(
                "UPDATE organizations SET rules = '{{\"methods\": [{methods}], \"second_step\": false}}'"
            );
            fixture.database.run(set).await;
        };
        let takes = async |number: u8| {
            let invited = store.invited(hash(number), now()).await.unwrap().unwrap();
            (invited.takes_passkey(), invited.takes_password())
        };
        invite(store, &by, &new("hand@example.com", hash(1))).await;
        for (number, address, through) in [
            (2, "letter@example.com", MailRoute::Installation),
            (3, "own@example.com", MailRoute::Organization),
        ] {
            let link = by_mail(hash(number), a.organization, through);
            let link = NewInvitation {
                link,
                ..new(address, hash(number))
            };
            invite(store, &by, &link).await;
        }
        for (methods, passkey, password) in [
            ("\"passkey\", \"password\"", true, true),
            ("\"passkey\"", true, false),
            ("\"password\"", false, true),
            ("\"email_code\"", false, false),
        ] {
            rules(methods).await;
            assert_eq!(takes(1).await, (passkey, false), "{methods}");
            assert_eq!(takes(2).await, (passkey, password), "{methods}");
            assert_eq!(takes(3).await, (passkey, false), "{methods}");
        }
        rules("\"password\"").await;
        let with_password = || NewPerson {
            means: NewMeans::Password("a hash".to_owned()),
            ..person()
        };
        for number in [1, 3] {
            let refused = store
                .join_as_new(hash(number), &with_password(), now())
                .await;
            assert_eq!(refused, Ok(Accepted::NeedsPasskey));
        }
        let new = with_password();
        let joined = store.join_as_new(hash(2), &new, now()).await;
        assert_eq!(joined, Ok(Accepted::Joined));
        let kept = store.password_of("letter@example.com").await.unwrap();
        assert_eq!(
            (kept.person, kept.hash.as_deref()),
            (Some(new.id), Some("a hash"))
        );
        let again = store.join_as_new(hash(2), &with_password(), now()).await;
        assert_eq!(again, Ok(Accepted::LinkOver));
    }

    /// With their password they sign in at an address, and that is about to be lost.
    #[tokio::test]
    async fn nobody_joins_their_last_way_in_away() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let person = a.member.person;
        let takes_a_password = "UPDATE organizations
            SET rules = '{\"methods\": [\"password\"], \"second_step\": false}'";
        fixture
            .database
            .run(format!(
                "{takes_a_password} WHERE name = 'org-a';
                DELETE FROM passkeys;
                DELETE FROM person_emails WHERE person_id = '{0}';
                UPDATE memberships SET address = 'admins-own@example.com' WHERE person_id = '{0}';
                INSERT INTO passwords VALUES ('{0}', 'hash', now() - interval '1 day')
                    ON CONFLICT (person_id) DO UPDATE SET changed_at = now() - interval '1 day';
                UPDATE session_proofs SET passkey_id = NULL, method = 'password' WHERE person_id = '{0}'",
                person.as_uuid()
            ))
            .await;
        let vouched = store.vouch("admins-own@example.com", None, true, now());
        assert!(matches!(vouched.await, Ok(Vouched::Now(..))));
        let by = inside(store, b, &b.admin).await;
        for (number, address) in [(1, "work@example.com"), (2, "admins-own@example.com")] {
            invite(store, &by, &new(address, hash(number))).await;
        }
        // It takes no passkey itself, so that is not why one is asked for.
        fixture.database.run(takes_a_password).await;
        let member = full(store, &a.member).await;
        let is_address = |one: &Opens| matches!(one, Opens::Address { .. });
        let needs = async |number: u8| {
            let joins = asked(store, hash(number), &member).await;
            [
                ticks(&joins, |_| true),
                ticks(&joins, |one| !is_address(one)),
            ]
            .map(|keeps| joins.needs_passkey(&keeps))
        };
        // Only when they do not keep it. To accept an invitation to that address is to keep it.
        assert_eq!(needs(1).await, [false, true]);
        assert_eq!(needs(2).await, [false, false]);
        let none = ticks(&asked(store, hash(1), &member).await, |one| {
            !is_address(one)
        });
        let parts = NameParts::default();
        let refused = store
            .join(hash(1), &member, &none, None, &parts, now())
            .await;
        assert_eq!(refused, Ok(Accepted::NeedsPasskey));
        assert_eq!(verified(&fixture, "admins-own@example.com").await, "true");

        let session = a.member.session.as_uuid();
        let other = format!(
            "INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
            SELECT gen_random_uuid(), person_id, pg_catalog.sha256('elsewhere'::bytea), expires_at
            FROM sessions WHERE id = '{session}'"
        );
        fixture.database.run(other).await;
        let passkey = passkey(person.as_uuid());
        let joined = store.join(hash(1), &member, &none, Some(&passkey), &parts, now());
        assert_eq!(joined.await, Ok(Accepted::Joined));
        assert_eq!(verified(&fixture, "admins-own@example.com").await, "false");
        // Whoever got in elsewhere with that address is out, and whoever has just joined is not.
        let open = format!(
            "SELECT string_agg(id::text, ' ') FROM sessions
            WHERE person_id = '{}' AND revoked_at IS NULL",
            person.as_uuid()
        );
        assert_eq!(fixture.database.value(open).await, session.to_string());
    }

    /// And where the two meet, whichever is first.
    #[tokio::test]
    async fn an_address_that_is_vouched_for_while_they_join_does_not_count_after() {
        for vouched_first in [true, false] {
            let fixture = Fixture::create().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            let by = inside(store, b, &b.admin).await;
            let theirs = "admins-own@example.com";
            let person = a.member.person.as_uuid();
            let show = format!(
                "UPDATE memberships SET address = '{theirs}' WHERE id = '{}'",
                a.member.membership.as_uuid()
            );
            fixture.database.run(show).await;
            store.vouch(theirs, None, true, now()).await.unwrap();
            store
                .take_back_address(theirs, now())
                .await
                .unwrap()
                .unwrap();
            sign_in_again(&fixture).await;
            invite(store, &by, &new("work@example.com", hash(1))).await;
            let member = full(store, &a.member).await;

            // The first is held in the middle of what it does.
            let hold = if vouched_first {
                format!("SELECT FROM person_emails WHERE address = '{theirs}' FOR UPDATE")
            } else {
                format!("SELECT pg_advisory_xact_lock(hashtextextended('{person}', 0))")
            };
            let mut holder = fixture.database.superuser().await;
            let hold = format!("BEGIN; {hold}");
            holder.execute(sqlx::AssertSqlSafe(hold)).await.unwrap();
            let vouch = {
                let store = store.clone();
                async move { store.vouch(theirs, None, true, now()).await.unwrap() }
            };
            let join = {
                let store = store.clone();
                async move { joins(&store, hash(1), &member, None).await.unwrap() }
            };
            let (vouched, joined) = if vouched_first {
                let vouched = tokio::spawn(vouch);
                fixture.database.until_waiting(1, || false).await;
                let joined = tokio::spawn(join);
                fixture
                    .database
                    .until_waiting(2, || joined.is_finished())
                    .await;
                (vouched, joined)
            } else {
                let joined = tokio::spawn(join);
                fixture.database.until_waiting(1, || false).await;
                let vouched = tokio::spawn(vouch);
                fixture
                    .database
                    .until_waiting(2, || vouched.is_finished())
                    .await;
                (vouched, joined)
            };
            holder.execute("ROLLBACK").await.unwrap();
            let vouched = vouched.await.unwrap();
            let joined = joined.await.unwrap();
            if vouched_first {
                // It was not there when they were asked, so they are asked again.
                assert_eq!(joined, Accepted::Unseen);
                let member = full(store, &a.member).await;
                let joins = asked(store, hash(1), &member).await;
                assert!(addresses(&joins).contains(&theirs));
                let keeps = ticks(&joins, |one| !matches!(one, Opens::Address { .. }));
                let none = NameParts::default();
                let joined = store
                    .join(hash(1), &member, &keeps, None, &none, now())
                    .await;
                assert_eq!(joined, Ok(Accepted::Joined));
            } else {
                assert_eq!(joined, Accepted::Joined);
            }
            assert_eq!(
                matches!(vouched, Vouched::Now(..)),
                vouched_first,
                "{vouched:?}"
            );
            assert_eq!(verified(&fixture, theirs).await, "false", "{vouched_first}");
        }
    }

    #[tokio::test]
    async fn whoever_runs_the_machine_vouches_for_an_address_and_the_log_says_so() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        for (number, side) in [(1, a), (2, b), (3, b)] {
            let by = Acting::operator(side.organization);
            let address = if number == 3 { "vega" } else { "robin" };
            let address = format!("{address}@example.com");
            invite(store, &by, &new(&address, hash(number))).await;
            let joined = store.join_as_new(hash(number), &person(), now()).await;
            assert_eq!(joined, Ok(Accepted::Joined));
        }
        let vouch = async |address: &str, organization: Option<&str>| {
            let asked = store.vouch(address, organization, false, now()).await;
            let done = store
                .vouch(address, organization, true, now())
                .await
                .unwrap();
            match &done {
                Vouched::Now(one, from) => {
                    assert_eq!(asked, Ok(Vouched::Would(one.clone(), from.clone())));
                }
                Vouched::Another => {}
                other => assert_eq!(asked.as_ref(), Ok(other)),
            }
            done
        };
        assert_eq!(vouch("who@example.com", None).await, Vouched::Nobody);
        let Vouched::Which(two) = vouch("robin@example.com", None).await else {
            panic!("two gave it")
        };
        assert_eq!(two.len(), 2);
        assert_eq!(verified(&fixture, "robin@example.com").await, "false false");
        let other = vouch("robin@example.com", Some("org-c")).await;
        assert_eq!(other, Vouched::Nobody);
        let Vouched::Now(one, _) = vouch("Robin@example.com", Some("org-b")).await else {
            panic!("one of them has it now")
        };
        assert_eq!(one.organizations, ["org-b"]);
        // From now on it is theirs, whoever else typed it.
        let again = vouch("robin@example.com", None).await;
        assert_eq!(again, Vouched::Before(one));
        assert_eq!(
            vouch("robin@example.com", Some("org-a")).await,
            Vouched::Nobody
        );
        let log =
            "SELECT string_agg(o.name || ' ' || l.actor || ' ' || (l.details #>> '{member,name}'),
                ', ') FROM audit_log l JOIN organizations o ON o.id = l.organization_id
            WHERE l.kind = 'address_vouched'";
        assert_eq!(
            fixture.database.value(log).await,
            "org-b operator Robin Vega"
        );

        // Somebody has shown that it is theirs, and left.
        let leave = "UPDATE memberships SET ended_at = now() WHERE address = 'robin@example.com'
            AND organization_id = ";
        fixture
            .database
            .run(format!("{leave}'{}'", b.organization))
            .await;
        // So it goes over, and whose it was is said.
        let Vouched::Now(one, Some(from)) = vouch("robin@example.com", Some("org-a")).await else {
            panic!("it goes over")
        };
        assert_eq!(
            (&*one.organizations, &*from.organizations),
            (&["org-a".to_owned()][..], &["org-b".to_owned()][..])
        );
        let theirs = "SELECT string_agg((e.verified_at IS NOT NULL)::text, ' ' ORDER BY m.ended_at)
            FROM person_emails e JOIN memberships m USING (person_id) WHERE e.address = 'robin@example.com'";
        assert_eq!(fixture.database.value(theirs).await, "false true");
        // It is taken back from whoever has it, and then it is nobody's.
        let left = store
            .take_back_address("ROBIN@example.com", now())
            .await
            .unwrap();
        assert_eq!(left.unwrap().organizations, ["org-a"]);
        let none = store.take_back_address("robin@example.com", now()).await;
        assert_eq!(none, Ok(None));
        // One that only an organization shows of them, since an admin changed it.
        let show = "UPDATE memberships SET address = 'new@example.com'
            WHERE address = 'vega@example.com'";
        fixture.database.run(show).await;
        let shown = vouch("New@example.com", None).await;
        assert!(matches!(shown, Vouched::Now(..)), "{shown:?}");
        assert_eq!(verified(&fixture, "New@example.com").await, "true");
        assert_eq!(verified(&fixture, "vega@example.com").await, "false");
        let Vouched::Now(vega, None) = shown else {
            panic!("theirs now")
        };
        assert_eq!(
            (vega.shown_by, vega.gave_it),
            (vec!["org-b".to_owned()], false)
        );
        let log = "SELECT string_agg(actor || organization_id, ' ' ORDER BY id) FROM audit_log
            WHERE kind = 'address_taken_back'";
        let written = format!("operator{} operator{}", b.organization, a.organization);
        assert_eq!(fixture.database.value(log).await, written);
        // Where they belong it is written down, and not where they once did.
        let was_there = format!(
            "INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
                SELECT uuidv7(), '{}', person_id, 'Vega', 'vega@example.com', now()
                FROM memberships WHERE address = 'new@example.com'",
            a.organization
        );
        fixture.database.run(was_there).await;
        let vega = store.take_back_address("new@example.com", now()).await;
        assert_eq!(vega.unwrap().unwrap().organizations.len(), 2);
        // But not before they said there that it is theirs: that it was shown to be is not for its admins.
        assert_eq!(fixture.database.value(log).await, written);
        let member = "SELECT id FROM memberships WHERE address = 'new@example.com'";
        let member = fixture.database.value(member).await.parse().unwrap();
        fixture
            .joined_with(MembershipId::from_uuid(member), "new@example.com")
            .await;
        let again = vouch("new@example.com", None).await;
        assert!(matches!(again, Vouched::Now(..)), "{again:?}");
        let vega = store.take_back_address("new@example.com", now()).await;
        assert!(vega.unwrap().is_some());
        let written = format!("{written} operator{}", b.organization);
        assert_eq!(fixture.database.value(log).await, written);
    }

    /// Links that are asked at the same moment are asked in one, and each is told what it is told alone.
    #[tokio::test]
    async fn a_link_that_waits_is_told_the_same_beside_one_that_works() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let hex = |n: u8| format!("decode(repeat('{n:02x}', 32), 'hex')");
        // One that waits and one that works in each of two organizations.
        for (side, waits, works) in [(a, 1, 3), (b, 2, 4)] {
            let (organization, role) = (side.organization, side.roles.member);
            let sql = format!(
                "UPDATE approvals SET link_hash = {} WHERE organization_id = '{organization}'
                    AND link_hash IS NOT NULL;
                INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at)
                VALUES (gen_random_uuid(), '{organization}', 'r{works}@example.com', '{role}', {},
                    now() + interval '1 day')",
                hex(waits),
                hex(works)
            );
            fixture.database.run(sql).await;
        }
        let ask = async |links: &[u8]| {
            let links: Vec<_> = links.iter().map(|n| [*n; 32]).collect();
            let found = store.clone().find_invitations(links.clone()).await;
            let found = found.unwrap();
            let is = links.iter().map(|link| match found.get(link) {
                Some(OfLink::Says(_)) => "works",
                Some(OfLink::Waits) => "waits",
                None => "over",
            });
            is.collect::<Vec<_>>().join(" ")
        };
        for (links, told) in [
            (&[1][..], "waits"),
            (&[3], "works"),
            (&[9], "over"),
            (&[1, 2], "waits waits"),
            (&[1, 3], "waits works"),
            (&[1, 4], "waits works"),
            (&[3, 1, 2, 4, 9], "works waits waits works over"),
        ] {
            assert_eq!(ask(links).await, told, "{links:?}");
        }
    }
}
