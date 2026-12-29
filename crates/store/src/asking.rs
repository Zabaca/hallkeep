//! Asking for access and the answer (ticket 25b). What a person sees of it is kept apart from what their
//! organizations see: see `hallkeep_core::AskedFor`.

use hallkeep_core::{
    ADMINS_TOLD, ASKED_AGAIN_FROM, ASKING_LASTS, AccessId, AccessRequest, AccessRequestFilter,
    AccessRequestId, Acting, Actor, Answer, AnswerToTell, Answers, AppId, AskedFor, AskedId,
    AskedState, Asker, AskingFailure, Asks, Event, Failure, Grant, Holder, JobId, Listed,
    MembershipId, NewJob, No, OrganizationId, Page, PassesOn, Permission, PersonId, Ref, Role,
    Said, Thing, ToTell, Whose, Work, YES_STANDS, may_ask,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::{Called, name_in};
use crate::error::{Error, Result};
use crate::manage::{listed, mention, missing, rows_of};
use crate::scope::{AsPerson, InOrganization, System, Tx};
use crate::sessions::{hold, not_disabled};

impl From<AskingFailure> for Error {
    fn from(failure: AskingFailure) -> Self {
        Failure::Asking(failure).into()
    }
}

impl Asks for Store {
    async fn asked_for(&self, person: PersonId) -> Result<Vec<AskedFor>> {
        self.as_person(person, |mut tx| async move {
            let all = tx.asked_for().await?;
            Ok((tx, all))
        })
        .await
    }

    async fn ask_for_access(
        &self,
        person: PersonId,
        app: AppId,
        title: &str,
        why: Option<&str>,
        named: Option<OrganizationId>,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            // Of two presses at once, the second finds what the first has noted.
            hold(person).fetch_optional(tx.connection()).await?;
            if may_ask(&tx.asked_for().await?, app, named, now) {
                tx.note_asking(app, title, why, named, now).await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

impl Tx<AsPerson> {
    /// What is open to them by now is only here when they waited for it and have not been told for long: their
    /// list of apps has it. What was given and does not open any more is not here either. Nothing is open to
    /// somebody who is disabled. Nor is what waits by name for an organization that they belong to and that does
    /// not have it, having joined it or come back since: they can ask there now.
    pub(crate) async fn asked_for(&mut self) -> Result<Vec<AskedFor>> {
        let rows = sqlx::query(
            "SELECT q.id, q.app_id, q.app_title::text, q.created_at, q.answered_at, q.reason, q.yes_at,
                q.named, q.asked_of
            FROM asked_access q
            CROSS JOIN LATERAL (SELECT EXISTS (
                SELECT FROM memberships m
                JOIN people p ON p.id = m.person_id AND p.disabled_at IS NULL
                JOIN access x ON x.organization_id = m.organization_id AND x.app_id = q.app_id
                JOIN apps a ON a.id = q.app_id AND a.disabled_at IS NULL
                WHERE m.person_id = $1 AND m.ended_at IS NULL
                    AND (q.named IS NULL OR m.organization_id = q.named) AND (x.membership_id = m.id
                    OR x.group_id IN (SELECT i.group_id FROM group_members i
                        WHERE i.organization_id = m.organization_id AND i.membership_id = m.id)))
                AS it_is OFFSET 0) opens
            WHERE q.person_id = $1 AND q.expires_at - now() > '0' AND CASE WHEN opens.it_is
                THEN coalesce(now() - q.yes_at < make_interval(secs => $2), false)
                ELSE q.yes_at IS NULL END
                AND NOT (num_nonnulls(q.answered_at, q.yes_at) = 0 AND q.asked_of IS NOT NULL
                    AND EXISTS (SELECT FROM memberships m
                        WHERE m.person_id = $1 AND m.organization_id = q.named AND m.ended_at IS NULL
                            AND (q.named <> ALL (q.asked_of)
                                OR coalesce(m.came_back_at > q.passed_on_at, false))))
            ORDER BY q.created_at DESC, q.id DESC",
        )
        .bind(self.person())
        .bind(YES_STANDS.as_seconds_f64())
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| {
            let answered_at: Option<OffsetDateTime> = row.try_get("answered_at")?;
            let reason = row.try_get("reason")?;
            Ok(AskedFor {
                id: AskedId::from_uuid(row.try_get("id")?),
                app: AppId::from_uuid(row.try_get("app_id")?),
                title: name_in(row, "app_title")?,
                asked_at: row.try_get("created_at")?,
                no: answered_at.map(|at| No { at, reason }),
                yes: row.try_get("yes_at")?,
                named: row
                    .try_get::<Option<Uuid>, _>("named")?
                    .map(OrganizationId::from_uuid),
                asked_of: organizations(row.try_get("asked_of")?),
            })
        };
        rows.iter().map(read).collect()
    }

    /// The same for whatever the reason was that they were turned away: one row, and one job that looks what
    /// can come of it.
    pub(crate) async fn note_asking(
        &mut self,
        app: AppId,
        title: &str,
        why: Option<&str>,
        named: Option<OrganizationId>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let person = PersonId::from_uuid(self.person());
        let id = AskedId::new();
        sqlx::query(
            "DELETE FROM asked_access
            WHERE person_id = $1 AND app_id = $2 AND named IS NOT DISTINCT FROM $3",
        )
        .bind(person.as_uuid())
        .bind(app.as_uuid())
        .bind(named.map(OrganizationId::as_uuid))
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO asked_access
                (person_id, app_id, id, app_title, why, created_at, expires_at, named)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(person.as_uuid())
        .bind(app.as_uuid())
        .bind(id.as_uuid())
        .bind(title)
        .bind(why)
        .bind(now)
        .bind(now + ASKING_LASTS + ASKED_AGAIN_FROM)
        .bind(named.map(OrganizationId::as_uuid))
        .execute(self.connection())
        .await?;
        self.queue(&NewJob {
            id: JobId::new(),
            whose: Whose::Person(person),
            app: None,
            key: id.to_string(),
            work: Work::PassOnAsking { asked: id },
            sealed: None,
        })
        .await
    }

    /// What there is to pass on, which is given once. Nothing when it is over by now, or no admin of any
    /// organization could help: they are disabled, or have been given it somewhere.
    async fn take_to_pass_on(
        &mut self,
        asked: AskedId,
        now: OffsetDateTime,
    ) -> Result<Option<Asked>> {
        let taken: Option<ToPassOn> = sqlx::query_as(
            "UPDATE asked_access SET passed_on_at = $3
            WHERE person_id = $1 AND id = $2 AND passed_on_at IS NULL AND answered_at IS NULL
            RETURNING app_id, why, created_at, named",
        )
        .bind(self.person())
        .bind(asked.as_uuid())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        let Some((app, why, created_at, named)) = taken else {
            return Ok(None);
        };
        let person = PersonId::from_uuid(self.person());
        let is_enabled = not_disabled(person)
            .fetch_optional(self.connection())
            .await?;
        let all = self.asked_for().await?;
        let still_wanted = all.iter().any(|one| one.id == asked && one.yes.is_none());
        let asked = Asked {
            app: AppId::from_uuid(app),
            why,
            created_at,
            named: named.map(OrganizationId::from_uuid),
        };
        let goes_on =
            is_enabled == Some(true) && still_wanted && now < asked.created_at + ASKING_LASTS;
        Ok(goes_on.then_some(asked))
    }

    /// Whom an asking was passed on to.
    async fn note_asked_of(
        &mut self,
        asked: AskedId,
        asked_of: &[(OrganizationId, MembershipId, String)],
    ) -> Result<()> {
        let asked_of: Vec<_> = asked_of.iter().map(|(of, ..)| of.as_uuid()).collect();
        sqlx::query("UPDATE asked_access SET asked_of = $3 WHERE person_id = $1 AND id = $2")
            .bind(self.person())
            .bind(asked.as_uuid())
            .bind(asked_of)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// An organization has said no. What was asked of it by name has its answer. What was asked without a name
    /// has it once no other of those that were asked can say yes any more: until then they wait. It is what is
    /// answered here, and None when nothing is, the named one if both are.
    async fn told_no(
        &mut self,
        app: AppId,
        by: OrganizationId,
        reason: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<Option<AskedId>> {
        // Of two organizations that say no at once, the second sees that the first has.
        sqlx::query("SELECT FROM asked_access WHERE person_id = $1 AND app_id = $2 FOR UPDATE")
            .bind(self.person())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        let told: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "UPDATE asked_access q SET answered_at = $3, reason = $4
            WHERE q.person_id = $1 AND q.app_id = $2 AND num_nonnulls(q.answered_at, q.yes_at) = 0
                AND coalesce(q.named = $5, q.asked_of IS NULL OR $5 = ANY(q.asked_of))
                AND NOT EXISTS (
                    SELECT FROM access_requests r
                    WHERE r.person_id = $1 AND r.app_id = $2 AND r.expires_at - $3::timestamptz > '0'
                        AND coalesce(r.organization_id = q.named,
                            q.asked_of IS NULL OR r.organization_id = ANY(q.asked_of)))
            RETURNING q.id, q.named",
        )
        .bind(self.person())
        .bind(app.as_uuid())
        .bind(now)
        .bind(reason)
        .bind(by.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let named = told.iter().find(|(_, named)| named.is_some());
        let told = named.or(told.first());
        Ok(told.map(|(id, _)| AskedId::from_uuid(*id)))
    }

    /// The answer as their pages have it, and none of anybody who is disabled.
    async fn answer_to_tell(
        &mut self,
        asked: AskedId,
        now: OffsetDateTime,
    ) -> Result<Option<AnswerToTell>> {
        let all = self.asked_for().await?;
        let Some(one) = all.into_iter().find(|one| one.id == asked) else {
            return Ok(None);
        };
        let said = match one.state(now) {
            AskedState::Yes => Said::Yes,
            AskedState::No { .. } => Said::No {
                with_a_reason: one.no.is_some_and(|no| no.reason.is_some()),
            },
            AskedState::Never | AskedState::Waits | AskedState::Unanswered => return Ok(None),
        };
        // Not the address and the name that the organization has which answered: they may have another of each
        // elsewhere, and would read from where the letter goes who it was (refusal R33).
        let to: Option<(String, Called)> = sqlx::query_as(
            "SELECT e.address::text, p.name::text FROM person_emails e JOIN people p ON p.id = e.person_id
            WHERE e.person_id = $1 AND e.verified_at IS NOT NULL AND p.disabled_at IS NULL
            ORDER BY e.verified_at, e.id LIMIT 1",
        )
        .bind(self.person())
        .fetch_optional(self.connection())
        .await?;
        Ok(to.map(|(to, Called(name))| AnswerToTell {
            to,
            name,
            app: one.title,
            said,
        }))
    }
}

/// Whether $1 is not disabled and has shown the address $2 to be theirs, in their own scope.
const IS_THEIRS: &str =
    "SELECT EXISTS (SELECT FROM person_emails e JOIN people p ON p.id = e.person_id
        WHERE e.person_id = $1 AND e.address_key = lower($2 COLLATE \"C\")
            AND e.verified_at IS NOT NULL AND p.disabled_at IS NULL)";

/// The app, why they ask, when they did and the organization that was named.
type ToPassOn = (Uuid, Option<String>, OffsetDateTime, Option<Uuid>);

fn organizations(ids: Option<Vec<Uuid>>) -> Option<Vec<OrganizationId>> {
    ids.map(|ids| ids.into_iter().map(OrganizationId::from_uuid).collect())
}

/// What somebody asked for, on its way to their organizations.
struct Asked {
    app: AppId,
    why: Option<String>,
    created_at: OffsetDateTime,
    /// Then it goes to this one alone: an admin of another could not give what they ask for.
    named: Option<OrganizationId>,
}

impl PassesOn for Store {
    async fn pass_on_asking(
        &self,
        person: PersonId,
        id: AskedId,
        now: OffsetDateTime,
    ) -> Result<()> {
        // All organizations in one step: what was answered in the first is not asked again because the
        // second could not be reached.
        self.as_person(person, |tx| async move {
            let mut tx = tx.hold_places().await?;
            let Some(asked) = tx.take_to_pass_on(id, now).await? else {
                return Ok((tx.anywhere(), ()));
            };
            let mut places = tx.own_places().await?;
            places.retain(|(organization, ..)| {
                asked.named.is_none_or(|named| named == *organization)
            });
            tx.note_asked_of(id, &places).await?;
            let mut tx = tx.anywhere();
            for (organization, membership, _) in places {
                let mut there = tx.in_organization(organization).await?;
                there.ask_here(person, membership, &asked).await?;
                tx = there.anywhere();
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn who_waits(
        &self,
        organization: OrganizationId,
        admin: MembershipId,
        now: OffsetDateTime,
    ) -> Result<Option<ToTell>> {
        self.in_organization(
            organization,
            |tx| async move { tx.who_waits(admin, now).await },
        )
        .await
    }

    async fn answer_to_tell(
        &self,
        organization: OrganizationId,
        member: MembershipId,
        asked: AskedId,
        now: OffsetDateTime,
    ) -> Result<Option<AnswerToTell>> {
        self.in_organization(organization, |mut tx| async move {
            // Only whose it is. The answer is theirs also when they have left since.
            let found: Option<Uuid> = sqlx::query_scalar(
                "SELECT person_id FROM memberships WHERE organization_id = $1 AND id = $2",
            )
            .bind(tx.organization())
            .bind(member.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let Some(person) = found else {
                return Ok((tx.anywhere(), None));
            };
            let mut own = tx.as_person(PersonId::from_uuid(person)).await?;
            let answer = own.answer_to_tell(asked, now).await?;
            Ok((own.anywhere(), answer))
        })
        .await
    }
}

/// $1 is the organization, and $2 is now. Whether one is over is asked in a way for which there is no index:
/// with old counts, Postgres would go through all of everybody's that are not, to find a few by both. For the
/// same reason each of those who ask is looked up by itself, and whoever has the same name by that alone: the
/// organization is in `name_here`.
macro_rules! select_requests {
    ($rest:literal) => {
        concat!(
            "SELECT r.id, r.why, r.created_at, r.expires_at, r.person_id,
                m.id AS membership_id, m.name::text AS membership_name, m.address::text,
                m.address_said, m.is_stranger,
                EXISTS (SELECT FROM memberships o
                    WHERE o.name_here = m.name_here AND o.id <> m.id AND o.ended_at IS NULL)
                    AS name_is_shared,
                p.id AS app_id, p.name::text AS app_name, p.title::text AS app_title
            FROM access_requests r
            CROSS JOIN LATERAL (SELECT * FROM memberships
                WHERE organization_id = r.organization_id AND id = r.membership_id OFFSET 0) m
            JOIN apps p ON p.id = r.app_id
            WHERE r.organization_id = $1 AND r.expires_at - $2::timestamptz > '0' ",
            $rest
        )
    };
}

/// A request, and what is not to be shown of whoever asks.
struct Found {
    request: AccessRequest,
    person: PersonId,
    /// Whether they have said here that the address is theirs.
    address_is_said: bool,
}

fn read(row: &PgRow) -> Result<Found> {
    let request = AccessRequest {
        id: AccessRequestId::from_uuid(row.try_get("id")?),
        person: Asker {
            id: MembershipId::from_uuid(row.try_get("membership_id")?),
            name: name_in(row, "membership_name")?,
            address: row.try_get("address")?,
            // Until it is looked up: see [`Tx::with_verified`].
            address_is_verified: false,
            name_is_shared: row.try_get("name_is_shared")?,
            is_stranger: row.try_get("is_stranger")?,
        },
        app: mention(row, ["app_id", "app_name", "app_title"], AppId::from_uuid)?,
        why: row.try_get("why")?,
        created_at: row.try_get("created_at")?,
        expires_at: row.try_get("expires_at")?,
    };
    Ok(Found {
        request,
        person: PersonId::from_uuid(row.try_get("person_id")?),
        address_is_said: row.try_get("address_said")?,
    })
}

fn the_one(requests: Vec<AccessRequest>) -> Result<AccessRequest> {
    let one = requests.into_iter().next();
    one.ok_or(missing(Thing::AccessRequest))
}

impl Tx<InOrganization> {
    /// Looks who of them has shown that their address is theirs, which the organization cannot see: all at
    /// once, and only of an address that they have said here to be theirs.
    async fn with_verified(self, found: Vec<Found>) -> Result<(Self, Vec<AccessRequest>)> {
        let to_look_up = || found.iter().filter(|one| one.address_is_said);
        if to_look_up().next().is_none() {
            let requests = found.into_iter().map(|one| one.request).collect();
            return Ok((self, requests));
        }
        let people: Vec<Uuid> = to_look_up().map(|one| one.person.as_uuid()).collect();
        let addresses: Vec<String> = to_look_up()
            .map(|one| one.request.person.address.to_ascii_lowercase())
            .collect();
        let here = OrganizationId::from_uuid(self.organization());
        let mut finding = self.enter(System::FindPerson).await?;
        let verified: Vec<Uuid> = sqlx::query_scalar(
            // One after the other, each by the index of addresses.
            "SELECT q.person_id FROM unnest($1::uuid[], $2::text[]) AS q (person_id, address_key)
            CROSS JOIN LATERAL (SELECT FROM person_emails WHERE address_key = q.address_key
                AND person_id = q.person_id AND verified_at IS NOT NULL OFFSET 0) e",
        )
        .bind(people)
        .bind(addresses)
        .fetch_all(finding.connection())
        .await?;
        let tx = finding.in_organization(here).await?;
        let requests = found.into_iter().map(|mut one| {
            one.request.person.address_is_verified =
                one.address_is_said && verified.contains(&one.person.as_uuid());
            one.request
        });
        Ok((tx, requests.collect()))
    }

    /// Makes a request where the app is open to the organization, and has its admins told. Where it is
    /// not open, nothing is noted either.
    async fn ask_here(
        &mut self,
        person: PersonId,
        membership: MembershipId,
        asked: &Asked,
    ) -> Result<()> {
        // One that is over and was not cleared away yet is in the way of this one.
        sqlx::query(
            "DELETE FROM access_requests
            WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3",
        )
        .bind(self.organization())
        .bind(asked.app.as_uuid())
        .bind(membership.as_uuid())
        .execute(self.connection())
        .await?;
        let id = AccessRequestId::new();
        let made = sqlx::query(
            "INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, why,
                created_at, expires_at)
            SELECT $1, $2, s.app_id, $4, $5, $6, $7, $8 FROM app_organizations s
            WHERE s.app_id = $3 AND s.served_organization_id = $2",
        )
        .bind(id.as_uuid())
        .bind(self.organization())
        .bind(asked.app.as_uuid())
        .bind(membership.as_uuid())
        .bind(person.as_uuid())
        .bind(&asked.why)
        .bind(asked.created_at)
        .bind(asked.created_at + ASKING_LASTS)
        .execute(self.connection())
        .await?;
        if made.rows_affected() == 0 {
            return Ok(());
        }
        let request = self.request(id, asked.created_at).await?.request;
        let event = Event::AccessAsked {
            member: request.person.named(),
            app: request.app,
        };
        self.record(Actor::Person(membership), &event).await?;
        self.tell_admins(id, membership).await
    }

    /// One letter to each admin but whoever asks, if nobody else waits for them already.
    async fn tell_admins(&mut self, new: AccessRequestId, but: MembershipId) -> Result<()> {
        if !self.can_write().await? {
            return Ok(());
        }
        // Somebody who waits already, and then somebody else than them. Each is found at once, however many
        // wait: one person has only so many. When there are two, each admin has heard of one of them.
        // With old counts, Postgres would gather all of the organization's to sort them.
        sqlx::query("SET LOCAL enable_bitmapscan = off")
            .execute(self.connection())
            .await?;
        let mut first: Option<Uuid> = None;
        for _ in 0..2 {
            let other: Option<Uuid> = sqlx::query_scalar(
                "SELECT membership_id FROM access_requests
                WHERE organization_id = $1 AND id <> $2 AND expires_at - now() > '0'
                    AND membership_id IS DISTINCT FROM $3 ORDER BY id LIMIT 1",
            )
            .bind(self.organization())
            .bind(new.as_uuid())
            .bind(first)
            .fetch_optional(self.connection())
            .await?;
            match (first, other) {
                (Some(_), Some(_)) => return Ok(()),
                (None, Some(_)) => first = other,
                (_, None) => break,
            }
        }
        let may = Role::ALL.into_iter();
        let may = may.filter(|role| role.may(Permission::ManageAccess));
        let may: Vec<_> = may.map(Role::as_str).collect();
        // When only an admin's own waits, that one alone has not heard of any.
        let admins: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT h.membership_id FROM roles r
            JOIN membership_roles h ON h.organization_id = r.organization_id AND h.role_id = r.id
            WHERE r.organization_id = $1 AND r.app_id IS NULL AND r.key::text = ANY($2)
                AND h.membership_id <> $3 AND ($5::uuid IS NULL OR h.membership_id = $5)
            ORDER BY h.membership_id LIMIT $4",
        )
        .bind(self.organization())
        .bind(&may)
        .bind(but.as_uuid())
        .bind(ADMINS_TOLD)
        .bind(first)
        .fetch_all(self.connection())
        .await?;
        for admin in admins {
            self.tell_who_waits(MembershipId::from_uuid(admin)).await?;
        }
        Ok(())
    }

    /// Whoever may answer from now on, and could not before, hears that somebody waits: the letter went to those who
    /// could when the first of them asked, and there may have been nobody.
    pub(crate) async fn tell_new_admin(&mut self, admin: MembershipId) -> Result<()> {
        let somebody_waits: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM access_requests
                WHERE organization_id = $1 AND expires_at - now() > '0' AND membership_id <> $2)",
        )
        .bind(self.organization())
        .bind(admin.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if somebody_waits && self.can_write().await? {
            self.tell_who_waits(admin).await?;
        }
        Ok(())
    }

    async fn can_write(&mut self) -> Result<bool> {
        if self.sends_mail {
            return Ok(true);
        }
        let own = "SELECT EXISTS (SELECT FROM mail_settings WHERE organization_id = $1)";
        let own = sqlx::query_scalar(own).bind(self.organization());
        Ok(own.fetch_one(self.connection()).await?)
    }

    async fn tell_who_waits(&mut self, admin: MembershipId) -> Result<()> {
        let organization = OrganizationId::from_uuid(self.organization());
        self.queue(&NewJob {
            id: JobId::new(),
            whose: Whose::Organization(organization),
            app: None,
            // Where one waits for the mail server already, it says the same.
            key: format!("who waits, to {admin}"),
            work: Work::TellWhoWaits { admin },
            sealed: None,
        })
        .await
    }

    async fn who_waits(
        mut self,
        admin: MembershipId,
        now: OffsetDateTime,
    ) -> Result<(Self, Option<ToTell>)> {
        let admin = self.person_here(admin).await?;
        let may = |role: &Role| role.may(Permission::ManageAccess);
        if admin.ended_at.is_some() || !admin.roles.iter().any(may) {
            return Ok((self, None));
        }
        let first = sqlx::query(select_requests!(
            "AND r.membership_id <> $3 ORDER BY r.id LIMIT 1"
        ))
        .bind(self.organization())
        .bind(now)
        .bind(admin.id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(first) = first else {
            return Ok((self, None));
        };
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM access_requests
            WHERE organization_id = $1 AND expires_at - $2::timestamptz > '0' AND membership_id <> $3",
        )
        .bind(self.organization())
        .bind(now)
        .bind(admin.id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let (person, is_said): (Uuid, bool) = sqlx::query_as(
            "SELECT person_id, address_said FROM memberships WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(admin.id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        // The organization can have a mail server of its own, and would read there who gets a letter.
        if !is_said {
            return Ok((self, None));
        }
        let is_theirs = sqlx::query_scalar(IS_THEIRS)
            .bind(person)
            .bind(admin.address.clone());
        if !self.ask_as(PersonId::from_uuid(person), is_theirs).await? {
            return Ok((self, None));
        }
        let own = "SELECT id, name::text, title::text FROM organizations WHERE id = $1";
        let own = sqlx::query(own).bind(self.organization());
        let own = own.fetch_one(self.connection()).await?;
        let organization = mention(&own, ["id", "name", "title"], OrganizationId::from_uuid)?;
        let (tx, first) = self.with_verified(vec![read(&first)?]).await?;
        let to_tell = ToTell {
            admin,
            organization,
            first: the_one(first)?,
            waiting: waiting.unsigned_abs(),
        };
        Ok((tx, Some(to_tell)))
    }

    async fn request(&mut self, id: AccessRequestId, now: OffsetDateTime) -> Result<Found> {
        let row = sqlx::query(select_requests!("AND r.id = $3"))
            .bind(self.organization())
            .bind(now)
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        read(&row.ok_or(missing(Thing::AccessRequest))?)
    }

    /// Everything that an answer does, whoever gives it and by whichever way.
    async fn answer(
        mut self,
        by: &Acting,
        id: AccessRequestId,
        answer: &Answer,
        now: OffsetDateTime,
    ) -> Result<(Self, (AccessRequest, Option<Grant>))> {
        let found = self.request(id, now).await?;
        let person = found.person;
        let (tx, request) = self.with_verified(vec![found]).await?;
        self = tx;
        let request = the_one(request)?;
        if self.is_on_the_word_of(person) {
            return Err(AskingFailure::Own.into());
        }
        let reason = match answer {
            Answer::Yes { group, role } => {
                let to = match group {
                    Some(group) => Holder::Group(self.group_of(group, request.person.id).await?),
                    None => Holder::Person(request.person.id),
                };
                let app = Ref::Id(request.app.id);
                // The request goes with it, as it does whenever they are given access.
                let grant = self
                    .give(by, AccessId::new(), &app, &to, role.as_ref())
                    .await?;
                return Ok((self, (request, Some(grant))));
            }
            Answer::No { reason } => reason.as_deref(),
        };
        sqlx::query("DELETE FROM access_requests WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        // At a customer of the app a no counts like a taking, which its key does not undo (migration 0065). It is
        // forgotten when a person there gives them the app.
        sqlx::query(
            "INSERT INTO app_access_taken (organization_id, app_id, membership_id)
            SELECT $1, o.app_id, $3 FROM app_organizations o
            WHERE o.served_organization_id = $1 AND o.app_id = $2 AND o.made_for_app
            ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(request.app.id.as_uuid())
        .bind(request.person.id.as_uuid())
        .execute(self.connection())
        .await?;
        let event = Event::AccessDeclined {
            member: request.person.named(),
            app: request.app.clone(),
        };
        self.record(by.actor(), &event).await?;
        let here = OrganizationId::from_uuid(self.organization());
        let mut own = self.as_person(person).await?;
        let told = own.told_no(request.app.id, here, reason, now).await?;
        let mut tx = own.in_organization(here).await?;
        if let Some(asked) = told {
            let member = request.person.id;
            tx.queue(&NewJob {
                id: JobId::new(),
                whose: Whose::Organization(here),
                app: None,
                key: format!("answer to {asked}"),
                work: Work::TellAnswer { asked, member },
                sealed: None,
            })
            .await?;
        }
        Ok((tx, (request, None)))
    }

    /// The group, when they are in it: access that is given to any other opens nothing for them.
    async fn group_of(
        &mut self,
        group: &Ref<hallkeep_core::GroupId>,
        member: MembershipId,
    ) -> Result<Ref<hallkeep_core::GroupId>> {
        let group = self.group(group).await?.id;
        let is_in: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM group_members
                WHERE organization_id = $1 AND group_id = $2 AND membership_id = $3)",
        )
        .bind(self.organization())
        .bind(group.as_uuid())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if is_in {
            Ok(Ref::Id(group))
        } else {
            Err(Failure::NotInGroup.into())
        }
    }
}

impl Answers for Store {
    async fn access_requests(
        &self,
        by: &Acting,
        filter: &AccessRequestFilter,
        page: Page<AccessRequestId>,
        now: OffsetDateTime,
    ) -> Result<Listed<AccessRequest>> {
        self.read(by, |mut tx| async move {
            let rows = sqlx::query(select_requests!(
                "AND ($3::uuid IS NULL OR r.id > $3) AND ($5::uuid IS NULL OR r.app_id = $5)
                AND ($6::uuid IS NULL OR r.membership_id = $6)
                AND ($7::text IS NULL OR split_part(m.address_key, '@', -1) = $7)
                ORDER BY r.id LIMIT $4"
            ))
            .bind(tx.organization())
            .bind(now)
            .bind(page.after.map(AccessRequestId::as_uuid))
            .bind(rows_of(&page))
            .bind(filter.app.map(AppId::as_uuid))
            .bind(filter.person.map(MembershipId::as_uuid))
            .bind(&filter.domain)
            .fetch_all(tx.connection())
            .await?;
            let Listed { items, more } = listed(rows, page.limit, read)?;
            let (tx, items) = tx.with_verified(items).await?;
            Ok((tx, Listed { items, more }))
        })
        .await
    }

    async fn access_request(
        &self,
        by: &Acting,
        id: AccessRequestId,
        now: OffsetDateTime,
    ) -> Result<AccessRequest> {
        self.read(by, |mut tx| async move {
            let found = tx.request(id, now).await?;
            let (tx, request) = tx.with_verified(vec![found]).await?;
            Ok((tx, the_one(request)?))
        })
        .await
    }

    async fn answer_access_request(
        &self,
        by: &Acting,
        id: AccessRequestId,
        answer: &Answer,
        now: OffsetDateTime,
    ) -> Result<(AccessRequest, Option<Grant>)> {
        self.change(by, Permission::ManageAccess, |tx, _| {
            tx.answer(by, id, answer, now)
        })
        .await
    }
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        ApprovalFailure, Approvals, AskedState, Decision, Departures, GrantFilter, GroupId,
        Management, NotAllowed, Risk, Role, Yes, decide_access, standing,
    };
    use sqlx::Executor;
    use std::sync::atomic::{AtomicBool, Ordering};
    use time::Duration;
    use tokio::time::sleep;

    use super::*;
    use crate::approvals::{asked_for, to_ask};
    use crate::manage::tests::{agent, inside, key_by};
    use crate::testing::{Fixture, Member, Side, end_membership, patient};

    /// This part's share of the changes that [`crate::changes`] makes.
    pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
        let now = OffsetDateTime::now_utc();
        let first = Page {
            after: None,
            limit: 100,
        };
        let operator = Acting::operator(walk.side.organization);
        let filter = AccessRequestFilter::default();
        let all = walk.store.access_requests(&operator, &filter, first, now);
        let all = all.await.unwrap().items;
        let of = |member: MembershipId| all.iter().find(|one| one.person.id == member).unwrap().id;
        let yes = Answer::Yes {
            group: None,
            role: None,
        };
        let (member, shared) = (walk.side.member.membership, walk.side.shared.membership);
        let done = walk
            .store
            .answer_access_request(walk.by, of(member), &yes, now);
        walk.did("answer_access_request yes", done.await).await;
        let no = Answer::No { reason: None };
        let done = walk
            .store
            .answer_access_request(walk.by, of(shared), &no, now);
        walk.did("answer_access_request no", done.await).await;
    }

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    const YES: Answer = Answer::Yes {
        group: None,
        role: None,
    };

    fn no(reason: &str) -> Answer {
        Answer::No {
            reason: Some(reason.to_owned()),
        }
    }

    /// Another app of A, which nobody has access to. What the fixture has of asking is gone.
    async fn payroll(fixture: &Fixture) -> AppId {
        let (app, own) = (AppId::new(), fixture.a.organization);
        let sql = format!(
            "DELETE FROM asked_access; DELETE FROM access_requests; DELETE FROM jobs;
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
            VALUES ('{app}', '{own}', '{}', 'payroll', 'Payroll')",
            fixture.issuer
        );
        fixture.database.run(sql).await;
        fixture.open_app(app, own, own).await;
        app
    }

    async fn ask(fixture: &Fixture, who: &Member, app: AppId, now: OffsetDateTime) {
        let store = &fixture.store;
        let why = Some("For the month's end.");
        let asked = store.ask_for_access(who.person, app, "Payroll", why, None, now);
        asked.await.unwrap();
    }

    /// Does what waits to be passed on.
    async fn pass_on(fixture: &Fixture, now: OffsetDateTime) {
        let sql = "SELECT coalesce(string_agg(person_id || ' ' || (data ->> 'asked'), ',' ORDER BY id), '')
            FROM jobs WHERE kind = 'pass_on_asking' AND done_at IS NULL";
        let jobs = fixture.database.value(sql).await;
        for job in jobs.split(',').filter(|job| !job.is_empty()) {
            let (person, asked) = job.split_once(' ').unwrap();
            let person = PersonId::from_uuid(person.parse().unwrap());
            let done = fixture
                .store
                .pass_on_asking(person, asked.parse().unwrap(), now);
            done.await.unwrap();
        }
        let done =
            "UPDATE jobs SET done_at = now() WHERE done_at IS NULL AND kind = 'pass_on_asking'";
        fixture.database.run(done).await;
    }

    async fn waiting(fixture: &Fixture, side: &Side) -> Vec<AccessRequest> {
        let by = Acting::operator(side.organization);
        let page = Page {
            after: None,
            limit: 100,
        };
        let filter = AccessRequestFilter::default();
        let all = fixture.store.access_requests(&by, &filter, page, now());
        all.await.unwrap().items
    }

    async fn one(fixture: &Fixture, side: &Side) -> AccessRequest {
        let mut all = waiting(fixture, side).await;
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }

    /// Where somebody stands with the only thing that they asked for.
    async fn state(fixture: &Fixture, who: &Member) -> Option<(AskedState, Option<String>)> {
        let all = fixture.store.asked_for(who.person).await.unwrap();
        assert!(all.len() < 2, "{all:?}");
        let one = all.first()?;
        let reason = one.no.as_ref().and_then(|no| no.reason.clone());
        Some((one.state(now()), reason))
    }

    const WAITS: Option<(AskedState, Option<String>)> = Some((AskedState::Waits, None));

    const SAID_YES: Option<(AskedState, Option<String>)> = Some((AskedState::Yes, None));

    /// Whom there is a letter for with an answer, by their names in the organization that answered.
    async fn answers(fixture: &Fixture) -> String {
        let sql = "SELECT coalesce(string_agg(m.name, ' ' ORDER BY m.name), '') FROM jobs j
            JOIN memberships m ON m.organization_id = j.organization_id AND m.id::text = j.data ->> 'member'
            JOIN asked_access q ON q.person_id = m.person_id AND q.id::text = j.data ->> 'asked'
            WHERE j.kind = 'tell_answer'";
        let all = "SELECT count(*) FROM jobs WHERE kind = 'tell_answer'";
        let names = fixture.database.value(sql).await;
        let all = fixture.database.value(all).await;
        assert_eq!(all, names.split_whitespace().count().to_string());
        names
    }

    /// The kinds of the log's newest entries about asking and access, with who did it and to whom.
    async fn noted(fixture: &Fixture, side: &Side) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(concat_ws(' ', kind, actor, actor_name,
                details #>> '{{member,name}}', details #>> '{{app,name}}'), ', ' ORDER BY id), '')
            FROM audit_log WHERE organization_id = '{}' AND kind LIKE 'access_%'",
            side.organization
        );
        fixture.database.value(sql).await
    }

    /// Whoever says yes sees whose name it is: the address beside it, and whether that is known to be theirs.
    #[tokio::test]
    async fn an_admin_sees_whose_name_it_is() {
        let fixture = Fixture::create().await;
        let (database, a, store) = (&fixture.database, &fixture.a, &fixture.store);
        let app = payroll(&fixture).await;
        ask(&fixture, &a.member, app, now()).await;
        pass_on(&fixture, now()).await;
        let (person, me) = (a.member.person.as_uuid(), a.member.membership.as_uuid());
        let member = format!("WHERE id = '{me}'");
        let is = async || {
            let one = one(&fixture, a).await;
            let by = Acting::operator(a.organization);
            let same = store.access_request(&by, one.id, now()).await.unwrap();
            assert_eq!(one, same);
            let told = store.who_waits(a.organization, a.admin.membership, now());
            assert_eq!(told.await.unwrap().unwrap().first, one);
            let is = one.person;
            (is.address, is.address_is_verified, is.name_is_shared)
        };
        for (who, address) in [
            (&a.admin, "admin-a@example.com"),
            (&a.member, "member-a@example.com"),
        ] {
            fixture.joined_with(who.membership, address).await;
        }
        let own = "member-a@example.com".to_owned();
        assert_eq!(is().await, (own.clone(), true, false));
        let not_shown = "UPDATE person_emails SET verified_at = NULL WHERE person_id =";
        database.run(format!("{not_shown} '{person}'")).await;
        assert_eq!(is().await, (own.clone(), false, false));

        // Nobody learns by writing another address which ones they have elsewhere.
        let other = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (gen_random_uuid(), '{person}', 'elsewhere@example.com', now());
            UPDATE memberships SET address = 'elsewhere@example.com' {member}"
        );
        database.run(other).await;
        let elsewhere = "elsewhere@example.com".to_owned();
        assert_eq!(is().await, (elsewhere.clone(), false, false));
        // They come back with it, or say that it is theirs. A new name takes nothing from that.
        fixture.joined_with(a.member.membership, &elsewhere).await;
        let renamed = format!("UPDATE memberships SET name = 'Kim', changed_at = now() {member}");
        database.run(renamed).await;
        assert_eq!(is().await, (elsewhere, true, false));
        // Another person's address is not theirs, however often that one has shown it.
        fixture
            .joined_with(a.member.membership, "admin-a@example.com")
            .await;
        assert!(!is().await.1);

        let (admin, ended) = (a.admin.membership.as_uuid(), a.ended.membership.as_uuid());
        let named = |id: Uuid, name: &str| {
            format!("UPDATE memberships SET name = '{name}' WHERE id = '{id}'")
        };
        database.run(named(me, "Zo\u{eb} Park")).await;
        // Whoever has left is nobody to take them for, nor is anybody of another organization.
        database.run(named(ended, "Zo\u{eb} Park")).await;
        let there = fixture.b.member.membership.as_uuid();
        database.run(named(there, "Zo\u{eb} Park")).await;
        assert!(!is().await.2);
        // The last has a Cyrillic letter, a space without width and two spaces.
        for reads_the_same in ["zoe park", "Z\u{43e}\u{eb}\u{200b}  Park"] {
            database.run(named(admin, "Robin Vega")).await;
            assert!(!is().await.2);
            database.run(named(admin, reads_the_same)).await;
            assert!(is().await.2, "{reads_the_same:?}");
        }
    }

    /// A name from before there was a rule for them is read without what nobody sees.
    #[tokio::test]
    async fn an_old_name_is_read_without_its_marks() {
        let fixture = Fixture::create().await;
        let app = payroll(&fixture).await;
        let marked = "UPDATE apps SET title = U&'Pay\\200Broll\\202E';
            UPDATE memberships SET name = U&'\\202EkraP\\202C miK'";
        fixture.database.run(marked).await;
        ask(&fixture, &fixture.a.member, app, now()).await;
        pass_on(&fixture, now()).await;
        let one = one(&fixture, &fixture.a).await;
        assert_eq!(one.app.title, "Payroll");
        assert_eq!(one.person.name, "kraP miK");
    }

    /// Refusal R33: whoever is turned away learns the same whatever the reason was. Only one of these can
    /// be let in by an admin, and what is kept for them, what is queued and what they see is the same.
    #[tokio::test]
    async fn asking_leaves_the_same_whatever_the_reason_was() {
        let fixture = Fixture::create().await;
        let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
        let app = payroll(&fixture).await;
        let disable = format!(
            "UPDATE people SET disabled_at = now() WHERE id = '{}'; DELETE FROM jobs",
            a.shared.person.as_uuid()
        );
        database.run(disable).await;
        let everyone = [&a.member, &b.member, &a.ended, &a.shared];
        let at = now();
        for who in everyone {
            ask(&fixture, who, app, at).await;
        }
        // But for whose it is, the id of what they asked and the organizations that are theirs.
        let kept =
            "SELECT count(DISTINCT to_jsonb(q) - '{person_id,id,passed_on_at,asked_of}'::text[])
            || ' of ' || count(*) || ', ' || count(passed_on_at) FROM asked_access q";
        let queued = "SELECT count(DISTINCT (to_jsonb(j) #- '{data,asked}') - '{id,person_id,key,line,created_at,
                next_at}'::text[]) || ' of ' || count(*) || ' ' || min(kind) || ' '
                || bool_and(key = data ->> 'asked' AND sealed IS NULL) FROM jobs j";
        assert_eq!(database.value(kept).await, "1 of 4, 0");
        assert_eq!(database.value(queued).await, "1 of 4 pass_on_asking true");
        let see = async |who: &Member| {
            let mut all = store.asked_for(who.person).await.unwrap();
            assert_eq!(all.len(), 1);
            all[0].id = AskedId::from_uuid(Uuid::nil());
            // Read only where an app names one of them.
            all[0].asked_of = None;
            all.remove(0)
        };
        let before = see(&a.member).await;
        assert_eq!(before.state(at), AskedState::Waits);
        for _ in 0..2 {
            for who in everyone {
                assert_eq!(see(who).await, before);
            }
            // And after somebody has looked, the first alone waits for an admin.
            pass_on(&fixture, at).await;
        }
        assert_eq!(database.value(kept).await, "1 of 4, 4");
        // Passed on to their own organizations, with the app or without it, and to none for who is disabled.
        let of = async |who: &Member| {
            let mut all = store.asked_for(who.person).await.unwrap();
            all.remove(0).asked_of
        };
        assert_eq!(of(&a.member).await, Some(vec![a.organization]));
        assert_eq!(of(&b.member).await, Some(vec![b.organization]));
        assert_eq!(of(&a.shared).await, None);
        assert_eq!(one(&fixture, a).await.person.id, a.member.membership);
        assert_eq!(waiting(&fixture, b).await, []);
        assert_eq!(
            noted(&fixture, a).await,
            "access_asked person member member payroll"
        );
        assert_eq!(noted(&fixture, b).await, "");
    }

    /// Nothing that changes at the organization changes what they see, but the answer. Once there was a yes and it
    /// does not open any more, nothing is left of it, and they can ask anew.
    #[tokio::test]
    async fn what_someone_sees_says_nothing_of_their_organization() {
        let fixture = Fixture::create().await;
        let (database, a) = (&fixture.database, &fixture.a);
        let app = payroll(&fixture).await;
        ask(&fixture, &a.member, app, now()).await;
        pass_on(&fixture, now()).await;
        let closed = format!("DELETE FROM app_organizations WHERE app_id = '{app}'");
        for change in [
            format!("UPDATE apps SET title = 'Wages', name = 'wages' WHERE id = '{app}'"),
            format!("UPDATE apps SET disabled_at = now() WHERE id = '{app}'"),
            closed,
        ] {
            assert_eq!(waiting(&fixture, a).await.len(), 1, "{change}");
            database.run(change).await;
            let seen = fixture.store.asked_for(a.member.person).await.unwrap();
            assert_eq!(seen[0].title, "Payroll");
            assert_eq!(state(&fixture, &a.member).await, WAITS);
        }
        assert_eq!(waiting(&fixture, a).await, []);
        // They were given it, and it does not open: they are disabled.
        fixture.open_app(app, a.organization, a.organization).await;
        let given = format!(
            "UPDATE apps SET disabled_at = NULL;
            UPDATE people SET disabled_at = now() WHERE id = '{}';
            INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{}', '{app}', '{}')",
            a.member.person.as_uuid(),
            a.organization,
            a.member.membership
        );
        database.run(given).await;
        assert_eq!(state(&fixture, &a.member).await, None);
        let enabled = "UPDATE people SET disabled_at = NULL";
        database
            .run(format!("SET session_replication_role = replica; {enabled}"))
            .await;
        assert_eq!(state(&fixture, &a.member).await, SAID_YES);
        // The app itself is gone, also for whoever still has a page that names it.
        let gone = format!(
            "DELETE FROM access WHERE app_id = '{app}'; DELETE FROM apps WHERE id = '{app}'"
        );
        database.run(gone).await;
        assert_eq!(state(&fixture, &a.member).await, None);
        ask(&fixture, &a.shared, app, now()).await;
        pass_on(&fixture, now()).await;
        assert_eq!(state(&fixture, &a.shared).await, WAITS);
        assert_eq!(waiting(&fixture, a).await, []);

        // They leave.
        let app = payroll(&fixture).await;
        ask(&fixture, &a.member, app, now()).await;
        pass_on(&fixture, now()).await;
        assert_eq!(waiting(&fixture, a).await.len(), 1);
        let by = Acting::operator(a.organization);
        let left = fixture
            .store
            .end_membership(&by, a.member.membership, now());
        left.await.unwrap();
        assert_eq!(waiting(&fixture, a).await, []);
        assert_eq!(state(&fixture, &a.member).await, WAITS);
    }

    #[tokio::test]
    async fn asking_twice_is_asking_once_until_it_is_answered() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let app = payroll(&fixture).await;
        let start = now();
        let (one_of, two_of) = (
            store.ask_for_access(a.member.person, app, "Payroll", Some("one"), None, start),
            store.ask_for_access(a.member.person, app, "Payroll", Some("two"), None, start),
        );
        let (first, second) = tokio::join!(one_of, two_of);
        assert_eq!((first, second), (Ok(()), Ok(())));
        assert_eq!(database.value("SELECT count(*) FROM jobs").await, "1");
        pass_on(&fixture, start).await;
        ask(&fixture, &a.member, app, start).await;
        let request = one(&fixture, a).await;
        assert!(["one", "two"].contains(&request.why.as_deref().unwrap()));
        // The job is done again when its copy stopped before saying so.
        let again = "UPDATE jobs SET done_at = NULL WHERE kind = 'pass_on_asking'";
        let again = format!("SET session_replication_role = replica; {again}");
        database.run(again.clone()).await;
        pass_on(&fixture, start).await;
        assert_eq!(one(&fixture, a).await, request);

        let by = inside(store, a, &a.admin).await;
        let answer = no("The office does that.");
        let done = store.answer_access_request(&by, request.id, &answer, start);
        assert_eq!(done.await, Ok((request, None)));
        database.run(again).await;
        pass_on(&fixture, start).await;
        assert_eq!(waiting(&fixture, a).await, []);
        let again_from = start + Duration::days(7);
        let refused = state(&fixture, &a.member).await.unwrap();
        // Postgres keeps microseconds.
        let AskedState::No { again_from: found } = refused.0 else {
            panic!("{refused:?}");
        };
        let apart = found.unwrap() - again_from;
        assert!(apart.abs() < Duration::MILLISECOND);
        assert_eq!(refused.1.as_deref(), Some("The office does that."));
        // Not before the week is over.
        ask(&fixture, &a.member, app, start + Duration::days(6)).await;
        assert_eq!(state(&fixture, &a.member).await, Some(refused));
        ask(&fixture, &a.member, app, start + Duration::days(7)).await;
        assert_eq!(state(&fixture, &a.member).await, WAITS);
        pass_on(&fixture, start + Duration::days(7)).await;
        assert_eq!(waiting(&fixture, a).await.len(), 1);
    }

    #[tokio::test]
    async fn nobody_waits_for_more_than_ten_apps_or_longer_than_30_days() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let app = payroll(&fixture).await;
        let many = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT gen_random_uuid(), '{}', '{}', 'app' || n, 'App' FROM generate_series(1, 10) n",
            a.organization, fixture.issuer
        );
        database.run(many).await;
        let ids = "SELECT string_agg(id::text, ' ') FROM apps WHERE name LIKE 'app%'";
        let start = now();
        for id in database.value(ids).await.split(' ') {
            ask(&fixture, &a.member, id.parse().unwrap(), start).await;
        }
        ask(&fixture, &a.member, app, start).await;
        let asked = async || store.asked_for(a.member.person).await.unwrap();
        assert_eq!(asked().await.len(), 10);
        assert_eq!(database.value("SELECT count(*) FROM jobs").await, "10");
        // Somebody else's do not count.
        ask(&fixture, &a.shared, app, start).await;
        assert_eq!(state(&fixture, &a.shared).await, WAITS);

        // Each goes by itself, first where an admin sees it.
        pass_on(&fixture, start).await;
        let request = one(&fixture, a).await;
        assert_eq!(request.expires_at - request.created_at, Duration::days(30));
        let earlier = |days: i32| {
            format!(
                "SET session_replication_role = replica;
                UPDATE access_requests SET created_at = created_at - interval '{days} days',
                    expires_at = expires_at - interval '{days} days';
                UPDATE asked_access SET created_at = created_at - interval '{days} days',
                    expires_at = expires_at - interval '{days} days'"
            )
        };
        database.run(earlier(30)).await;
        assert_eq!(waiting(&fixture, a).await, []);
        let by = Acting::operator(a.organization);
        let late = store.answer_access_request(&by, request.id, &YES, now());
        assert_eq!(late.await, Err(missing(Thing::AccessRequest)));
        let unanswered = Some((AskedState::Unanswered, None));
        assert_eq!(state(&fixture, &a.shared).await, unanswered);
        assert_eq!(asked().await.len(), 10);
        let there = "SELECT (SELECT count(*) FROM access_requests) || ' '
            || (SELECT count(*) FROM asked_access)";
        store.remove_expired().await.unwrap();
        assert_eq!(database.value(there).await, "0 11");
        database.run(earlier(7)).await;
        assert_eq!(asked().await, []);
        store.remove_expired().await.unwrap();
        assert_eq!(database.value(there).await, "0 0");
    }

    /// Whoever gives access by hand has said yes too, also in an organization that did not use the app when they
    /// asked, and so did not know of it. They are told once, and as long as it is open to them.
    #[tokio::test]
    async fn getting_in_any_way_is_a_yes_and_is_told_once() {
        for (way, is_known) in [
            ("to them", true),
            ("to their group", true),
            ("into a group with access", true),
            ("by a yes", true),
            ("to them", false),
            ("to their group", false),
            ("into a group with access", false),
        ] {
            let fixture = Fixture::create().await;
            let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
            let app = payroll(&fixture).await;
            let by = inside(store, a, &a.admin).await;
            let sales = GroupId::new();
            let group = format!(
                "INSERT INTO groups (id, organization_id, name, title)
                VALUES ('{sales}', '{0}', 'sales', 'Sales');
                INSERT INTO access (id, organization_id, app_id, group_id)
                VALUES (gen_random_uuid(), '{0}', '{app}', '{sales}')",
                a.organization
            );
            database.run(group).await;
            // Another one asks too, whom none of it lets in. They are not in the group.
            let leaves = format!(
                "DELETE FROM group_members WHERE membership_id = '{}'",
                a.shared.membership
            );
            database.run(leaves).await;
            ask(&fixture, &a.shared, app, now()).await;
            ask(&fixture, &a.member, app, now()).await;
            pass_on(&fixture, now()).await;
            let mut all = waiting(&fixture, a).await;
            assert_eq!(all.len(), 2, "{way}");
            let theirs = all.pop().unwrap();
            if !is_known {
                database.run("DELETE FROM access_requests").await;
            }
            assert_eq!(answers(&fixture).await, "", "{way}");
            let (app_ref, member) = (Ref::Id(app), a.member.membership);
            let to = |to: Holder<_, _>| (app_ref.clone(), to);
            match way {
                "to them" => {
                    let (app, to) = to(Holder::Person(member));
                    drop(
                        store
                            .grant(&by, &app, &to, None, None, now())
                            .await
                            .unwrap(),
                    );
                }
                "to their group" => {
                    let (app, to) = to(Holder::Group(Ref::Id(a.group)));
                    drop(
                        store
                            .grant(&by, &app, &to, None, None, now())
                            .await
                            .unwrap(),
                    );
                }
                "into a group with access" => {
                    let group = Ref::Id(sales);
                    drop(store.add_to_group(&by, &group, member).await.unwrap());
                }
                _ => {
                    let done = store.answer_access_request(&by, theirs.id, &YES, now());
                    let (request, grant) = done.await.unwrap();
                    assert_eq!((request.id, grant.unwrap().app.id), (theirs.id, app));
                }
            }
            if is_known {
                let left = one(&fixture, a).await;
                assert_eq!(left.person.id, a.shared.membership, "{way}");
            }
            assert_eq!(state(&fixture, &a.member).await, SAID_YES, "{way}");
            assert_eq!(answers(&fixture).await, "member", "{way}");
            // To give it in another way as well is not another answer.
            let again = format!(
                "INSERT INTO access (id, organization_id, app_id, membership_id, role_id)
                SELECT gen_random_uuid(), '{0}', '{app}', '{member}', NULL
                WHERE NOT EXISTS (SELECT FROM access WHERE app_id = '{app}' AND membership_id = '{member}');
                INSERT INTO access (id, organization_id, app_id, group_id)
                SELECT gen_random_uuid(), '{0}', '{app}', '{1}'
                WHERE NOT EXISTS (SELECT FROM access WHERE app_id = '{app}' AND group_id = '{1}')",
                a.organization, a.group
            );
            database.run(again).await;
            assert_eq!(answers(&fixture).await, "member", "{way}");
            // It is taken again. It does not say that it is open, nor that they wait: nobody sees them wait.
            let taken = format!(
                "DELETE FROM access WHERE app_id = '{app}' AND organization_id = '{}'",
                a.organization
            );
            database.run(taken).await;
            assert_eq!(state(&fixture, &a.member).await, None, "{way}");
            ask(&fixture, &a.member, app, now()).await;
            assert_eq!(state(&fixture, &a.member).await, WAITS, "{way}");
            // Once they were in, there is nothing left that they wait for.
            let given = format!(
                "INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{0}', '{app}', '{member}');
                INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    issuer_id, auth_time, methods)
                SELECT gen_random_uuid(), '{0}', '{app}', membership_id, person_id, issuer_id,
                    now(), methods
                FROM app_sessions WHERE id = '{1}';
                DELETE FROM access WHERE app_id = '{app}'",
                a.organization, a.member.app_session
            );
            database.run(given).await;
            assert_eq!(state(&fixture, &a.member).await, None, "{way}");
            assert_eq!(state(&fixture, &a.shared).await, WAITS, "{way}");
        }
    }

    /// A yes stands for a week, and only for whoever still waited for it.
    #[tokio::test]
    async fn a_yes_stands_for_seven_days() {
        let fixture = Fixture::create().await;
        let (database, a) = (&fixture.database, &fixture.a);
        let app = payroll(&fixture).await;
        let give = format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{}', '{app}', '{}')",
            a.organization, a.member.membership
        );
        let earlier = |interval: &str| {
            format!(
                "SET session_replication_role = replica;
                UPDATE asked_access SET created_at = created_at - interval '{interval}',
                    expires_at = expires_at - interval '{interval}', yes_at = yes_at - interval '{interval}'"
            )
        };
        ask(&fixture, &a.member, app, now()).await;
        // By when it was given, and not by when what was asked for is over.
        database.run(earlier("1 day")).await;
        database.run(give.clone()).await;
        database.run(earlier("6 days 23 hours")).await;
        assert_eq!(state(&fixture, &a.member).await, SAID_YES);
        database.run(earlier("2 hours")).await;
        assert_eq!(state(&fixture, &a.member).await, None);
        let again = "DELETE FROM asked_access; DELETE FROM jobs; DELETE FROM access WHERE app_id =";
        database.run(format!("{again} '{app}'")).await;
        ask(&fixture, &a.member, app, now()).await;
        // On the last day that they wait.
        database.run(earlier("29 days 23 hours")).await;
        database.run(give.clone()).await;
        assert_eq!(state(&fixture, &a.member).await, SAID_YES);
        database.run(earlier("6 days 23 hours")).await;
        assert_eq!(state(&fixture, &a.member).await, SAID_YES);
        fixture.store.remove_expired().await.unwrap();
        assert_eq!(state(&fixture, &a.member).await, SAID_YES);
        database.run(earlier("2 hours")).await;
        assert_eq!(state(&fixture, &a.member).await, None);

        // After a no, or when nobody answered in time, it is no answer any more.
        for (over, was) in [
            ("answered_at = now()", "a no"),
            (
                "created_at = now() - interval '30 days', expires_at = now() + interval '7 days'",
                "unanswered",
            ),
        ] {
            database.run(format!("{again} '{app}'")).await;
            ask(&fixture, &a.member, app, now()).await;
            let over = format!("UPDATE asked_access SET {over}");
            database
                .run(format!("SET session_replication_role = replica; {over}"))
                .await;
            assert!(state(&fixture, &a.member).await.is_some(), "{was}");
            database.run(give.clone()).await;
            assert_eq!(state(&fixture, &a.member).await, None, "{was}");
            assert_eq!(answers(&fixture).await, "", "{was}");
        }
    }

    /// The letter says what the page says at that moment, and goes only to an address that is theirs.
    #[tokio::test]
    async fn the_letter_with_the_answer_says_what_the_page_does() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let app = payroll(&fixture).await;
        let (person, member) = (a.member.person.as_uuid(), a.member.membership);
        let tell = async || {
            let asked = "SELECT coalesce(min(id::text), '') FROM asked_access";
            let asked = database.value(asked).await;
            let asked = asked.parse().unwrap_or_else(|_| AskedId::new());
            let told = store.answer_to_tell(a.organization, member, asked, now());
            told.await.unwrap()
        };
        let run = async |sql: String| {
            let sql = format!("SET session_replication_role = replica; {sql}");
            database.run(sql).await;
        };
        // The organization has another name and address for them, also one that is theirs.
        run(format!(
            "UPDATE memberships SET address = 'later@example.com', name = 'Staff-7' WHERE id = '{member}';
            INSERT INTO person_emails (id, person_id, address, verified_at) VALUES
                (gen_random_uuid(), '{person}', 'typed@example.com', NULL),
                (gen_random_uuid(), '{person}', 'later@example.com', now() + interval '1 second')"
        ))
        .await;
        ask(&fixture, &a.member, app, now()).await;
        pass_on(&fixture, now()).await;
        assert_eq!(tell().await, None);
        let by = Acting::operator(a.organization);
        let request = one(&fixture, a).await.id;
        let done = store.answer_access_request(&by, request, &YES, now());
        done.await.unwrap();
        // What it is called now is nothing that they were told.
        run("UPDATE apps SET title = 'Wages' WHERE name = 'payroll'".to_owned()).await;
        let yes = AnswerToTell {
            to: "member-a@example.com".to_owned(),
            name: "member-a".to_owned(),
            app: "Payroll".to_owned(),
            said: Said::Yes,
        };
        assert_eq!(tell().await, Some(yes.clone()));

        // One that nobody has shown to be theirs may be a stranger's, and none is as good.
        let shown = |address: &str, at: &str| {
            format!(
                "UPDATE person_emails SET verified_at = {at}
                WHERE person_id = '{person}' AND address = '{address}'"
            )
        };
        run(shown("member-a@example.com", "NULL")).await;
        let later = AnswerToTell {
            to: "later@example.com".to_owned(),
            ..yes.clone()
        };
        assert_eq!(tell().await, Some(later));
        run(shown("later@example.com", "NULL")).await;
        assert_eq!(tell().await, None);
        run(shown("member-a@example.com", "now()")).await;
        let disabled =
            |at: &str| format!("UPDATE people SET disabled_at = {at} WHERE id = '{person}'");
        let ended =
            |at: &str| format!("UPDATE memberships SET ended_at = {at} WHERE id = '{member}'");
        let off = |at: &str| format!("UPDATE apps SET disabled_at = {at} WHERE id = '{app}'");
        for change in [&disabled as &dyn Fn(&str) -> String, &ended, &off] {
            run(change("now()")).await;
            assert_eq!(tell().await, None, "{}", change("now()"));
            run(change("NULL")).await;
            assert_eq!(tell().await, Some(yes.clone()), "{}", change("NULL"));
        }
        run(format!("DELETE FROM access WHERE app_id = '{app}'")).await;
        assert_eq!(tell().await, None);

        for (reason, with_a_reason) in [(None, false), (Some("Not now."), true)] {
            database
                .run("DELETE FROM asked_access; DELETE FROM jobs")
                .await;
            ask(&fixture, &a.member, app, now()).await;
            pass_on(&fixture, now()).await;
            let request = one(&fixture, a).await.id;
            let answer = Answer::No {
                reason: reason.map(str::to_owned),
            };
            let done = store.answer_access_request(&by, request, &answer, now());
            done.await.unwrap();
            assert_eq!(answers(&fixture).await, "Staff-7");
            let said = Said::No { with_a_reason };
            let told = Some(AnswerToTell {
                said,
                ..yes.clone()
            });
            assert_eq!(tell().await, told);
            // It is still what their page says when they have left.
            run(ended("now()")).await;
            assert_eq!(tell().await, told);
            run(ended("NULL")).await;
        }
    }

    /// Each organization has another name and another address for them, both of which are theirs. Whichever it
    /// was that answered, the letter is the same.
    #[tokio::test]
    async fn the_letter_with_the_answer_does_not_tell_which_organization_it_is_from() {
        let fixture = Fixture::create().await;
        let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
        let person = a.shared.person.as_uuid();
        for side in [a, b] {
            database
                .run(format!(
                    "UPDATE memberships SET name = 'At ' || organization_id, address = right(id::text, 8) || '@example.com'
                        WHERE id = '{0}';
                    INSERT INTO person_emails (id, person_id, address, verified_at)
                    SELECT gen_random_uuid(), '{person}', address, now() FROM memberships WHERE id = '{0}'",
                    side.shared.membership
                ))
                .await;
        }
        let app = payroll(&fixture).await;
        fixture.open_app(app, a.organization, b.organization).await;
        let mut all = Vec::new();
        for (last, first) in [(a, b), (b, a)] {
            for answer in [&YES, &no("Not here.")] {
                database
                    .run(format!(
                        "DELETE FROM asked_access; DELETE FROM access_requests; DELETE FROM jobs;
                        DELETE FROM access WHERE app_id = '{app}'"
                    ))
                    .await;
                ask(&fixture, &a.shared, app, now()).await;
                pass_on(&fixture, now()).await;
                for (side, answer) in [(first, &no("")), (last, answer)] {
                    let request = one(&fixture, side).await.id;
                    let by = Acting::operator(side.organization);
                    let done = store.answer_access_request(&by, request, answer, now());
                    done.await.unwrap();
                }
                let asked = database.value("SELECT id FROM asked_access").await;
                let (from, member) = (last.organization, last.shared.membership);
                let told = store.answer_to_tell(from, member, asked.parse().unwrap(), now());
                all.push(told.await.unwrap().unwrap());
            }
        }
        assert_eq!(all[..2], all[2..]);
        assert_ne!(all[0], all[1]);
    }

    /// Whoever asked for an app at two organizations, which the app had named one after the other, is told of each
    /// yes, by a letter for each.
    #[tokio::test]
    async fn whoever_asked_at_two_organizations_is_told_of_each_yes() {
        let fixture = Fixture::create().await;
        let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
        let person = a.shared.person.as_uuid();
        let named = "UPDATE memberships SET name = 'At-' || organization_id";
        database
            .run(format!("{named} WHERE person_id = '{person}'"))
            .await;
        let app = payroll(&fixture).await;
        fixture.open_app(app, a.organization, b.organization).await;
        for side in [a, b] {
            let (who, named) = (a.shared.person, Some(side.organization));
            let asked = store.ask_for_access(who, app, "Payroll", None, named, now());
            asked.await.unwrap();
        }
        pass_on(&fixture, now()).await;
        for side in [a, b] {
            let request = one(&fixture, side).await.id;
            let by = Acting::operator(side.organization);
            let done = store.answer_access_request(&by, request, &YES, now());
            done.await.unwrap();
        }
        let mut names = [a, b].map(|side| format!("At-{}", side.organization));
        names.sort();
        assert_eq!(answers(&fixture).await, names.join(" "));
        for side in [a, b] {
            let from = side.organization;
            let asked = format!("SELECT id FROM asked_access WHERE named = '{from}'");
            let asked = database.value(asked).await;
            let member = side.shared.membership;
            let told = store.answer_to_tell(from, member, asked.parse().unwrap(), now());
            let told = told.await.unwrap().map(|told| told.said);
            assert_eq!(told, Some(Said::Yes), "{from}");
        }
    }

    /// Only the functions of migration 0037 go by this name, and it opens nothing more than they need.
    #[tokio::test]
    async fn the_scope_that_notes_a_yes_may_do_no_more_than_that() {
        let fixture = Fixture::create().await;
        assert!(
            System::ALL
                .iter()
                .all(|purpose| purpose.name() != "answering")
        );
        let policies =
            "SELECT string_agg(concat_ws(' ', tablename, cmd), ', ' ORDER BY tablename, cmd)
            FROM pg_policies WHERE schemaname = 'hallkeep'
                AND coalesce(qual, '') || coalesce(with_check, '') LIKE '%answering%'";
        assert_eq!(
            fixture.database.value(policies).await,
            "asked_access SELECT, asked_access UPDATE"
        );
        // Nor is it left on after them: whoever gave access goes on as their organization.
        let app = payroll(&fixture).await;
        ask(&fixture, &fixture.a.member, app, now()).await;
        let (own, member) = (fixture.a.organization, fixture.a.member.membership);
        let mut tx = fixture
            .store
            .begin(InOrganization::from(own))
            .await
            .unwrap();
        for (what, noted) in [
            (
                format!(
                    "INSERT INTO access (id, organization_id, app_id, membership_id)
                    VALUES (gen_random_uuid(), '{own}', '{app}', '{member}')"
                ),
                1,
            ),
            (
                format!(
                    "INSERT INTO access (id, organization_id, app_id, group_id)
                    VALUES (gen_random_uuid(), '{own}', '{app}', '{}')",
                    fixture.a.group
                ),
                1,
            ),
            (
                format!(
                    "INSERT INTO group_members (organization_id, group_id, membership_id)
                    VALUES ('{own}', '{}', '{}')",
                    fixture.a.group, fixture.a.admin.membership
                ),
                1,
            ),
        ] {
            let what = sqlx::AssertSqlSafe(what);
            tx.connection().execute(what).await.unwrap();
            let count = "SELECT (SELECT count(*) FROM jobs WHERE kind = 'tell_answer'),
                (SELECT count(*) FROM asked_access)";
            let seen: (i64, i64) = sqlx::query_as(count)
                .fetch_one(tx.connection())
                .await
                .unwrap();
            assert_eq!(seen, (noted, 0));
        }
        // And in another scope, that one is what they go back to.
        let given = "DELETE FROM access WHERE membership_id IS NOT NULL";
        let given = format!("{given} AND organization_id = '{own}' AND app_id = '{app}'");
        let left = format!("DELETE FROM group_members WHERE organization_id = '{own}'");
        let gives = format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{own}', '{app}', '{member}')"
        );
        let joins = format!(
            "INSERT INTO group_members (organization_id, group_id, membership_id)
            VALUES ('{own}', '{}', '{member}')",
            fixture.a.group
        );
        for (before, answers) in [(given, gives), (left, joins)] {
            let scope = "SELECT set_config('hallkeep.system', 'find_person', true)";
            for what in [&before, scope, &answers] {
                let what = sqlx::AssertSqlSafe(what.to_owned());
                tx.connection().execute(what).await.unwrap();
            }
            let now = "SELECT current_setting('hallkeep.system')";
            let now = sqlx::query_scalar::<_, String>(now).fetch_one(tx.connection());
            assert_eq!(now.await.unwrap(), "find_person", "{answers}");
        }
    }

    /// Two organizations use the app. Neither learns of the other, and whoever asked hears no when both have
    /// said it.
    #[tokio::test]
    async fn each_organization_answers_for_itself_and_sees_no_other() {
        let fixture = Fixture::create().await;
        let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
        for at_once in [false, true] {
            let app = AppId::new();
            let sql = format!(
                "DELETE FROM asked_access; DELETE FROM access_requests;
                INSERT INTO apps (id, organization_id, issuer_id, name, title)
                VALUES ('{app}', '{}', '{}', 'payroll-{at_once}', 'Payroll')",
                a.organization, fixture.issuer
            );
            database.run(sql).await;
            for side in [a, b] {
                fixture
                    .open_app(app, a.organization, side.organization)
                    .await;
            }
            ask(&fixture, &a.shared, app, now()).await;
            pass_on(&fixture, now()).await;
            let (here, there) = (one(&fixture, a).await, one(&fixture, b).await);
            let at_a = Acting::operator(a.organization);
            let at_b = Acting::operator(b.organization);
            // One organization's request is nothing in the other.
            for answer in [&YES, &no("")] {
                let wrong = store.answer_access_request(&at_b, here.id, answer, now());
                assert_eq!(wrong.await, Err(missing(Thing::AccessRequest)));
            }
            let wrong = store.access_request(&at_b, here.id, now()).await;
            assert_eq!(wrong, Err(missing(Thing::AccessRequest)));
            // Nor is the other named anywhere.
            let other = b.organization.to_string();
            let log = format!(
                "SELECT string_agg(to_jsonb(l)::text, ' ') FROM audit_log l
                WHERE organization_id = '{}' AND kind LIKE 'access_%'",
                a.organization
            );
            let log = database.value(log).await;
            assert!(!format!("{here:?}{log}").contains(&other));

            let (not_here, nor_here) = (no("Not here."), no("Nor here."));
            let (at_a, at_b) = (
                store.answer_access_request(&at_a, here.id, &not_here, now()),
                store.answer_access_request(&at_b, there.id, &nor_here, now()),
            );
            if at_once {
                let (one, two) = tokio::join!(at_a, at_b);
                assert!(one.is_ok() && two.is_ok());
            } else {
                assert!(at_a.await.is_ok());
                assert_eq!(state(&fixture, &a.shared).await, WAITS);
                assert!(at_b.await.is_ok());
            }
            let (state, reason) = state(&fixture, &a.shared).await.unwrap();
            assert!(
                matches!(
                    state,
                    AskedState::No {
                        again_from: Some(_)
                    }
                ),
                "{state:?}"
            );
            let reason = reason.unwrap();
            assert!(if at_once {
                reason.ends_with("here.")
            } else {
                reason == "Nor here."
            });
            // One letter, from the one that said the last no.
            let letter = "SELECT string_agg(organization_id::text, ' ') FROM jobs WHERE kind = 'tell_answer'";
            let from = database.value(letter).await;
            let last = b.organization.to_string();
            assert!(
                from == last || at_once && from == a.organization.to_string(),
                "{from}"
            );
            database.run("DELETE FROM jobs").await;
        }
    }

    /// What was asked of an organization by name has its own answer and its own wait, whatever is asked of
    /// others before, meanwhile or after.
    #[tokio::test]
    async fn what_is_asked_by_name_stands_on_its_own() {
        let fixture = Fixture::create().await;
        let (store, database, a, b) = (&fixture.store, &fixture.database, &fixture.a, &fixture.b);
        let app = payroll(&fixture).await;
        fixture.open_app(app, a.organization, b.organization).await;
        let person = a.shared.person;
        let asks = async |organization| {
            let asked =
                store.ask_for_access(person, app, "Payroll", None, Some(organization), now());
            asked.await.unwrap();
            pass_on(&fixture, now()).await;
        };
        let stands = async |organization| {
            let all = store.asked_for(person).await.unwrap();
            let one = standing(&all, app, Some(organization), now())?;
            let reason = one.no.as_ref().and_then(|no| no.reason.clone());
            Some((one.state(now()), reason))
        };
        asks(a.organization).await;
        asks(b.organization).await;
        let (here, there) = (one(&fixture, a).await, one(&fixture, b).await);
        let by = Acting::operator(a.organization);
        let declined = no("Not here.");
        let done = store.answer_access_request(&by, here.id, &declined, now());
        done.await.unwrap();

        let refused = stands(a.organization).await.unwrap();
        assert!(matches!(
            refused.0,
            AskedState::No {
                again_from: Some(_)
            }
        ));
        assert_eq!(refused.1.as_deref(), Some("Not here."));
        assert_eq!(stands(b.organization).await, WAITS);
        // One that is none is asked for, and then each again: the no and the wait stay as they were.
        let none = OrganizationId::new();
        asks(none).await;
        assert_eq!(stands(none).await, WAITS);
        asks(a.organization).await;
        asks(b.organization).await;
        assert_eq!(stands(a.organization).await, Some(refused));
        assert_eq!(waiting(&fixture, a).await, []);
        assert_eq!(one(&fixture, b).await, there);
        // One letter, for the one that was asked.
        let letters = "SELECT count(*) FROM jobs WHERE kind = 'tell_answer'";
        assert_eq!(database.value(letters).await, "1");
    }

    /// One yes is enough. What another organization says after it changes nothing.
    #[tokio::test]
    async fn a_no_after_a_yes_elsewhere_is_no_answer() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let app = payroll(&fixture).await;
        fixture.open_app(app, a.organization, b.organization).await;
        ask(&fixture, &a.shared, app, now()).await;
        pass_on(&fixture, now()).await;
        let (here, there) = (one(&fixture, a).await.id, one(&fixture, b).await.id);
        let at_a = Acting::operator(a.organization);
        let done = store.answer_access_request(&at_a, here, &YES, now());
        done.await.unwrap();
        assert_eq!(state(&fixture, &a.shared).await, SAID_YES);
        let at_b = Acting::operator(b.organization);
        let answer = no("Not here.");
        let done = store.answer_access_request(&at_b, there, &answer, now());
        done.await.unwrap();
        assert_eq!(state(&fixture, &a.shared).await, SAID_YES);
        assert_eq!(answers(&fixture).await, "shared");
    }

    #[tokio::test]
    async fn only_who_may_give_access_answers_and_nobody_for_themselves() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let app = payroll(&fixture).await;
        let role = |member: &Member, role: Role| {
            format!(
                "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT '{0}', '{1}', id FROM roles WHERE organization_id = '{0}' AND key = '{2}'
                    AND app_id IS NULL",
                a.organization,
                member.membership,
                role.as_str()
            )
        };
        ask(&fixture, &a.member, app, now()).await;
        ask(&fixture, &a.admin, app, now()).await;
        pass_on(&fixture, now()).await;
        let all = waiting(&fixture, a).await;
        let of = |member: &Member| {
            let is_theirs = |one: &&AccessRequest| one.person.id == member.membership;
            all.iter().find(is_theirs).unwrap().id
        };
        let answers = async |by: &Acting, id, answer: &Answer| {
            let done = store.answer_access_request(by, id, answer, now()).await;
            done.map(|(_, grant)| grant.is_some())
        };
        // Whoever only reads.
        for (reader, name) in [(Role::Auditor, "reads"), (Role::Helper, "helps")] {
            database.run(role(&a.shared, reader)).await;
            let by = inside(store, a, &a.shared).await;
            assert_eq!(by.role(), reader, "{name}");
            for answer in [&YES, &no("")] {
                let refused = Err(Error::NotAllowed(NotAllowed::Permission));
                assert_eq!(answers(&by, of(&a.member), answer).await, refused, "{name}");
            }
        }
        // Their own, also with a key that they made, and though nobody else here could answer it now.
        let admin = inside(store, a, &a.admin).await;
        let (key, _) = key_by(store, &admin, "own", [7; 32]).await;
        let own: Error = AskingFailure::Own.into();
        for by in [&admin, &key] {
            for answer in [&YES, &no("")] {
                assert_eq!(answers(by, of(&a.admin), answer).await, Err(own.clone()));
            }
        }
        // Nor by a yes to somebody else's agent that answers them.
        let (agent, _) = agent(store, a, "ops", [8; 32]).await;
        let to_ask = to_ask(asked_for(Risk::MakesAdmin));
        let approval = store.ask(&agent, &to_ask, now()).await.unwrap().id;
        let allowed_by = |by: &Acting| {
            store.with_yes(Yes {
                approval,
                by: by.clone(),
                seen: to_ask.asked.seen.clone(),
            })
        };
        // Their yes would count for what is about them while nobody else can answer, and not for this.
        for answer in [&YES, &no("")] {
            let store = allowed_by(&admin);
            let done = store.answer_access_request(&agent, of(&a.admin), answer, now());
            assert_eq!(done.await.map(drop), Err(own.clone()));
        }
        database.run(role(&a.shared, Role::Admin)).await;
        let other = inside(store, a, &a.shared).await;
        for answer in [&YES, &no("Not now.")] {
            let id = of(&a.admin);
            let store = allowed_by(&admin);
            let done = store.answer_access_request(&agent, id, answer, now());
            assert_eq!(done.await.map(drop), Err(own.clone()));
            // By somebody else's it goes further, to whether this is what they said yes to.
            let store = allowed_by(&other);
            let done = store.answer_access_request(&agent, id, answer, now());
            let done = done.await.map(drop);
            let Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(_)))) = done
            else {
                panic!("{done:?}");
            };
        }
        assert_eq!(waiting(&fixture, a).await.len(), 2);
        // The machine's own key goes back to nobody, and an agent's answer is one like any other.
        assert_eq!(
            answers(&agent, of(&a.admin), &no("Not now.")).await,
            Ok(false)
        );
        assert_eq!(answers(&key, of(&a.member), &YES).await, Ok(true));
        assert_eq!(waiting(&fixture, a).await, []);
        assert_eq!(
            noted(&fixture, a).await,
            "access_asked person member member payroll, access_asked person admin admin payroll, \
             access_declined agent ops admin payroll, access_given agent own payroll"
        );
        let decided = decide_access(store, a.member.person, app, None, a.member.session, now());
        assert!(matches!(decided.await.unwrap(), Decision::Granted(_)));
    }

    /// They may not answer their own, and may give access by hand as before, also to themselves. That ends what
    /// they asked for, and the log says who gave it.
    #[tokio::test]
    async fn an_admin_who_gives_themselves_access_waits_no_more() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let app = payroll(&fixture).await;
        ask(&fixture, &a.admin, app, now()).await;
        pass_on(&fixture, now()).await;
        assert_eq!(one(&fixture, a).await.person.id, a.admin.membership);
        let by = inside(store, a, &a.admin).await;
        let to = Holder::Person(a.admin.membership);
        let app = Ref::Id(app);
        let given = store.grant(&by, &app, &to, None, None, now());
        drop(given.await.unwrap());
        assert_eq!(waiting(&fixture, a).await, []);
        assert_eq!(
            noted(&fixture, a).await,
            "access_asked person admin admin payroll, access_given person admin payroll"
        );
    }

    /// Of two who answer at once one does, and the other hears that it is over.
    #[tokio::test]
    async fn two_answers_at_once_are_one() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let app = payroll(&fixture).await;
        ask(&fixture, &a.member, app, now()).await;
        pass_on(&fixture, now()).await;
        let id = one(&fixture, a).await.id;
        let by = Acting::operator(a.organization);
        let answer = no("No.");
        let (yes, no) = tokio::join!(
            store.answer_access_request(&by, id, &YES, now()),
            store.answer_access_request(&by, id, &answer, now()),
        );
        let gone = Err(missing(Thing::AccessRequest));
        let filter = GrantFilter {
            app: Some(app),
            ..GrantFilter::default()
        };
        let page = Page {
            after: None,
            limit: 10,
        };
        let grants = store.grants(&by, &filter, page).await.unwrap().items.len();
        if yes.is_ok() {
            assert_eq!((no, grants), (gone, 1));
        } else {
            assert_eq!((yes, grants), (gone, 0));
            assert!(no.is_ok());
        }
    }

    /// While their asking is on its way to the admins, they leave, get in, or the app goes. Whichever comes
    /// first, nobody waits afterwards who has left, has access already, or asks for what is gone.
    #[tokio::test]
    async fn what_happens_while_it_is_passed_on_leaves_nobody_waiting() {
        for what in [
            "they leave",
            "to them",
            "to their group",
            "removed",
            "asked again",
        ] {
            let fixture = Fixture::create().await;
            let store = &patient(&fixture.store);
            let a = &fixture.a;
            // The app of the fixture, which can be removed as it stands, and which nobody has now.
            let nobody = "DELETE FROM asked_access; DELETE FROM access_requests; DELETE FROM jobs;
                DELETE FROM access";
            fixture.database.run(nobody).await;
            let app = a.app;
            let by = Acting::operator(a.organization);
            let (app_ref, member) = (Ref::Id(app), a.member.membership);
            ask(&fixture, &a.member, app, now()).await;
            let asked = store.asked_for(a.member.person).await.unwrap().remove(0);
            // It has looked at what they have, and stops where it writes, until the other one is done or has
            // waited for a while.
            let mut held = fixture.database.superuser().await;
            let stops = "CREATE FUNCTION stops() RETURNS trigger LANGUAGE plpgsql AS
                    'BEGIN PERFORM pg_catalog.pg_advisory_xact_lock(25); RETURN NEW; END';
                CREATE TRIGGER stops BEFORE INSERT ON hallkeep.access_requests
                    FOR EACH ROW EXECUTE FUNCTION stops();
                SELECT pg_catalog.pg_advisory_lock(25)";
            held.execute(stops).await.unwrap();
            let done = AtomicBool::new(false);
            let passes = store.pass_on_asking(a.member.person, asked.id, now());
            let change = async {
                fixture.database.until_waiting(1, || false).await;
                match what {
                    "they leave" => end_membership(store, &by, member).await.unwrap(),
                    "to them" | "to their group" => {
                        let to = if what == "to them" {
                            Holder::Person(member)
                        } else {
                            Holder::Group(Ref::Id(a.group))
                        };
                        let given = store.grant(&by, &app_ref, &to, None, None, now());
                        drop(given.await.unwrap());
                    }
                    "removed" => drop(store.remove_app(&by, &app_ref, None).await.unwrap()),
                    _ => ask(&fixture, &a.member, app, now()).await,
                }
                done.store(true, Ordering::Relaxed);
            };
            let lets_go = async {
                fixture.database.until_waiting(1, || false).await;
                // Long enough for a change that waits for nothing.
                for _ in 0..50 {
                    if done.load(Ordering::Relaxed) {
                        break;
                    }
                    sleep(std::time::Duration::from_millis(20)).await;
                }
                held.execute("SELECT pg_catalog.pg_advisory_unlock(25)")
                    .await
                    .unwrap();
            };
            let (passed, (), ()) = tokio::join!(passes, change, lets_go);
            passed.unwrap();
            let left = waiting(&fixture, a).await.len();
            assert_eq!(left, usize::from(what == "asked again"), "{what}");
            let rows = "SELECT count(*) FROM access_requests";
            let rows = fixture.database.value(rows).await;
            assert_eq!(rows, left.to_string(), "{what}");
            // And whoever was let in meanwhile hears that.
            if what.starts_with("to") {
                assert_eq!(state(&fixture, &a.member).await, SAID_YES, "{what}");
                assert_eq!(answers(&fixture).await, "member", "{what}");
            }
        }
    }

    #[tokio::test]
    async fn a_yes_can_be_for_a_group_that_they_are_in() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let app = payroll(&fixture).await;
        let other = format!(
            "INSERT INTO groups (id, organization_id, name, title)
            VALUES (gen_random_uuid(), '{}', 'sales', 'Sales')",
            a.organization
        );
        database.run(other).await;
        ask(&fixture, &a.member, app, now()).await;
        pass_on(&fixture, now()).await;
        let id = one(&fixture, a).await.id;
        let by = Acting::operator(a.organization);
        let to = |name: &str, role: Option<&str>| Answer::Yes {
            group: Some(Ref::Name(name.to_owned())),
            role: role.map(|role| Ref::Name(role.to_owned())),
        };
        for (answer, refused) in [
            (to("sales", None), Failure::NotInGroup),
            (to("none", None), Failure::NotFound(Thing::Group)),
            (to("staff", Some("editor")), Failure::NotFound(Thing::Role)),
        ] {
            let done = store.answer_access_request(&by, id, &answer, now()).await;
            assert_eq!(done.unwrap_err(), refused.into());
        }
        assert_eq!(state(&fixture, &a.member).await, WAITS);
        let answer = to("staff", None);
        let done = store.answer_access_request(&by, id, &answer, now()).await;
        let grant = done.unwrap().1.unwrap();
        assert!(matches!(grant.to, Holder::Group(group) if group.id == a.group));
        assert_eq!(state(&fixture, &a.member).await, SAID_YES);
    }

    /// Thousands wait in other organizations. Nothing that is done here goes through those, whatever Postgres
    /// counted last.
    #[tokio::test]
    async fn nobody_who_asks_or_answers_reads_what_all_others_asked_for() {
        const MANY: usize = 5_000;
        // Both tables of it.
        const ASKED: &str = "%access%";
        for (pages, of_indexes) in [(0, 2), (500, 200)] {
            let mut fixture = Fixture::create().await;
            let app = payroll(&fixture).await;
            let own = fixture.a.organization;
            let many = format!(
                "SET session_replication_role = replica;
                INSERT INTO asked_access (person_id, app_id, id, app_title, created_at, expires_at)
                SELECT uuidv7(), '{app}', uuidv7(), 'Payroll', now(), now() + interval '37 days'
                FROM generate_series(1, {MANY});
                INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id,
                    created_at, expires_at)
                SELECT uuidv7(), CASE WHEN n % 10 = 0 THEN '{own}' ELSE uuidv7() END,
                    CASE WHEN n % 20 = 0 THEN uuidv7() ELSE '{app}' END, uuidv7(), uuidv7(),
                    now(), now() + interval '30 days'
                FROM generate_series(1, {MANY}) n"
            );
            fixture.database.run(many).await;
            fixture.count_as(0, pages, of_indexes).await;
            let before = fixture.all_read_of(ASKED).await;
            let beside = fixture.all_read_of(ASKED).await - before;
            let by = Acting::operator(own);
            let (answer, app_ref) = (no("No."), Ref::Id(app));
            let everyone = AccessRequestFilter::default();
            for what in [
                "asking",
                "looking",
                "passing on",
                "the list",
                "a no",
                "a grant",
                "a group",
                "the letter",
            ] {
                // A grant answers another one, who asked too.
                let who = if what == "a grant" {
                    ask(&fixture, &fixture.a.shared, app, now()).await;
                    pass_on(&fixture, now()).await;
                    fixture.a.shared.membership
                } else {
                    fixture.a.member.membership
                };
                let id = format!(
                    "SELECT coalesce(min(id::text), '{}') FROM access_requests
                    WHERE organization_id = '{own}' AND app_id = '{app}' AND membership_id = '{who}'",
                    Uuid::nil()
                );
                let id: AccessRequestId = fixture.database.value(id).await.parse().unwrap();
                let before = fixture.all_read_of(ASKED).await;
                let (store, a) = (&fixture.store, &fixture.a);
                let page = Page {
                    after: None,
                    limit: 50,
                };
                match what {
                    "asking" => ask(&fixture, &a.member, app, now()).await,
                    "looking" => drop(store.asked_for(a.member.person).await.unwrap()),
                    "passing on" => pass_on(&fixture, now()).await,
                    "the list" => {
                        drop(
                            store
                                .access_requests(&by, &everyone, page, now())
                                .await
                                .unwrap(),
                        );
                    }
                    "a no" => {
                        let done = store.answer_access_request(&by, id, &answer, now());
                        done.await.unwrap();
                    }
                    "a group" => {
                        // It has access to another app.
                        let (group, admin) = (Ref::Id(a.group), a.admin.membership);
                        drop(store.add_to_group(&by, &group, admin).await.unwrap());
                    }
                    "the letter" => {
                        let told = store.answer_to_tell(own, who, AskedId::new(), now());
                        assert_eq!(told.await.unwrap(), None);
                    }
                    _ => {
                        let to = Holder::Person(who);
                        let given = store.grant(&by, &app_ref, &to, None, None, now());
                        given.await.unwrap();
                    }
                }
                let read = (fixture.all_read_of(ASKED).await - before).saturating_sub(beside);
                // The organization's own are a tenth of them, and can be read more than once.
                let most = MANY / 2;
                assert!(
                    read < most,
                    "{what} reads {read}, where Postgres counted {pages} pages"
                );
            }
            let left = "SELECT count(*) FROM access_requests WHERE why IS NOT NULL";
            assert_eq!(fixture.database.value(left).await, "0");
        }
    }

    /// Whose name it is takes a look for each who waits, and not one at everybody.
    #[tokio::test]
    async fn whose_name_it_is_is_looked_up_and_not_searched_for() {
        const MANY: usize = 5_000;
        const PAGE: u16 = 50;
        for (pages, of_indexes) in [(0, 2), (500, 200)] {
            let mut fixture = Fixture::create().await;
            let app = payroll(&fixture).await;
            let own = fixture.a.organization;
            let many = format!(
                "SET session_replication_role = replica;
                CREATE TEMPORARY TABLE one AS
                    SELECT uuidv7() AS id, n FROM generate_series(1, {MANY}) n;
                INSERT INTO people (id, name) SELECT id, 'Kim ' || n FROM one;
                INSERT INTO person_emails (id, person_id, address, verified_at)
                    SELECT uuidv7(), id, 'kim' || n || '@example.com', now() FROM one;
                INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                    SELECT id, '{own}', id, 'Kim ' || n / 2, 'kim' || n || '@example.com', true FROM one;
                INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id,
                    created_at, expires_at)
                SELECT uuidv7(), '{own}', '{app}', id, id, now(), now() + interval '30 days'
                FROM one WHERE n % 50 = 0"
            );
            fixture.database.run(many).await;
            fixture.count_as(0, pages, of_indexes).await;
            for (table, most) in [("memberships", 1_000), ("person_emails", 1_000)] {
                let before = fixture.all_read_of(table).await;
                let page = Page {
                    after: None,
                    limit: PAGE,
                };
                let (by, all) = (Acting::operator(own), AccessRequestFilter::default());
                let listed = fixture.store.access_requests(&by, &all, page, now());
                let listed = listed.await.unwrap().items;
                assert_eq!(listed.len(), usize::from(PAGE));
                let is = |one: &AccessRequest| {
                    one.person.address_is_verified && one.person.name_is_shared
                };
                assert!(listed.iter().all(is));
                let read = fixture.all_read_of(table).await - before;
                assert!(
                    read < most,
                    "{read} of {table} are read, where Postgres counted {pages} pages"
                );
            }
        }
    }

    /// A large group gets access while thousands wait: neither is gone through once for each of the other,
    /// whatever Postgres counted last.
    #[tokio::test]
    async fn a_group_gets_access_without_comparing_everybody_with_everybody() {
        const MANY: usize = 2_000;
        for (pages, of_indexes) in [(0, 2), (500, 200)] {
            let mut fixture = Fixture::create().await;
            let app = payroll(&fixture).await;
            let (own, group) = (fixture.a.organization, fixture.a.group);
            // Every other one of those who wait is in the group.
            let many = format!(
                "SET session_replication_role = replica;
                CREATE TEMPORARY TABLE one AS SELECT uuidv7() AS id, n FROM generate_series(1, {MANY}) n;
                INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id,
                    created_at, expires_at)
                SELECT uuidv7(), '{own}', '{app}', id, id, now(), now() + interval '30 days' FROM one;
                INSERT INTO asked_access (person_id, app_id, id, app_title, created_at, expires_at)
                SELECT id, '{app}', uuidv7(), 'Payroll', now(), now() + interval '37 days' FROM one;
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT id, '{own}', id, 'Kim ' || n, 'kim' || n || '@example.com' FROM one;
                INSERT INTO group_members (organization_id, group_id, membership_id)
                SELECT '{own}', '{group}', id FROM one WHERE n % 2 = 0"
            );
            fixture.database.run(many).await;
            fixture.count_as(0, pages, of_indexes).await;
            const TABLES: [&str; 3] = ["group_members", "memberships", "asked_access"];
            let mut before = Vec::new();
            for table in TABLES {
                before.push(fixture.all_read_of(table).await);
            }
            let (by, app) = (Acting::operator(own), Ref::Id(app));
            let to = Holder::Group(Ref::Id(group));
            let given = fixture.store.grant(&by, &app, &to, None, None, now());
            drop(given.await.unwrap());
            for (table, before) in TABLES.into_iter().zip(before) {
                let read = fixture.all_read_of(table).await - before;
                assert!(
                    read < MANY * 10,
                    "it reads {read} of {table}, where Postgres counted {pages} pages"
                );
            }
            for left in [
                "SELECT count(*) FROM access_requests",
                "SELECT count(*) FROM asked_access WHERE yes_at IS NULL",
                "SELECT count(*) FROM jobs WHERE kind = 'tell_answer'",
            ] {
                assert_eq!(fixture.database.value(left).await, (MANY / 2).to_string());
            }
        }
    }

    /// Whom there is a letter for, by their names.
    async fn letters(fixture: &Fixture, side: &Side) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(m.name, ' ' ORDER BY m.name), '') FROM jobs j
            JOIN memberships m ON m.id::text = j.data ->> 'admin'
            WHERE j.kind = 'tell_who_waits' AND j.done_at IS NULL AND j.organization_id = '{}'",
            side.organization
        );
        fixture.database.value(sql).await
    }

    #[tokio::test]
    async fn admins_get_one_letter_when_the_first_one_waits() {
        let fixture = Fixture::create().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let app = payroll(&fixture).await;
        let owner = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{}', '{}')",
            a.organization, a.shared.membership, a.roles.owner
        );
        database.run(owner).await;
        // An admin's own is nothing that they can answer.
        ask(&fixture, &a.admin, app, now()).await;
        pass_on(&fixture, now()).await;
        assert_eq!(letters(&fixture, a).await, "shared");
        let sent = "UPDATE jobs SET done_at = now() WHERE done_at IS NULL";
        database.run(sent).await;
        ask(&fixture, &a.member, app, now()).await;
        pass_on(&fixture, now()).await;
        assert_eq!(letters(&fixture, a).await, "admin");
        let shown = |address: &str| {
            format!("UPDATE memberships SET address = '{address}' WHERE name = 'admin'")
        };
        fixture
            .joined_with(a.admin.membership, "admin-a@example.com")
            .await;
        let tell = async |who: &Member| {
            let told = store.who_waits(a.organization, who.membership, now());
            told.await.unwrap()
        };
        let told = tell(&a.admin).await.unwrap();
        assert_eq!(
            (told.waiting, told.first.person.name.as_str()),
            (1, "member")
        );
        assert_eq!(told.organization.title, "Organization a");
        assert_eq!(told.admin.address, "admin-a@example.com");
        assert_eq!(tell(&a.shared).await.unwrap().waiting, 2);
        assert_eq!(tell(&a.member).await, None);
        // An address that somebody typed for them may be a stranger's.
        database.run(shown("typed@example.com")).await;
        assert_eq!(tell(&a.admin).await, None);
        // And one that they have shown gets a letter only once they say so here: the organization can have a mail
        // server of its own, and would read there which address is theirs.
        database.run(shown("admin-a@example.com")).await;
        assert_eq!(tell(&a.admin).await, None);
        fixture
            .joined_with(a.admin.membership, "admin-a@example.com")
            .await;
        assert_eq!(tell(&a.admin).await.unwrap().waiting, 1);
        // One who can open nothing here hears nothing of it either.
        for (at, told) in [("now()", None), ("NULL", Some(1))] {
            let disabled = format!(
                "SET session_replication_role = replica;
                UPDATE people SET disabled_at = {at} WHERE id = '{}'",
                a.admin.person.as_uuid()
            );
            database.run(disabled).await;
            let waiting = tell(&a.admin).await.map(|told| told.waiting);
            assert_eq!(waiting, told);
        }
        // When all are answered nobody is told of them any more, and the next is a first one again.
        let by = Acting::operator(a.organization);
        for one in waiting(&fixture, a).await {
            let answer = no("No.");
            let done = store.answer_access_request(&by, one.id, &answer, now());
            done.await.unwrap();
        }
        assert_eq!(tell(&a.shared).await, None);
        database.run(sent).await;
        // Without a mail server there is none.
        database.run("DELETE FROM asked_access").await;
        for (sends_mail, own_server, expected) in [
            (false, false, ""),
            (false, true, "admin shared"),
            (true, false, "admin shared"),
        ] {
            database
                .run("DELETE FROM asked_access; DELETE FROM access_requests; DELETE FROM jobs")
                .await;
            if own_server {
                let server = format!(
                    "INSERT INTO mail_settings (organization_id, host, port, sender)
                    VALUES ('{}', 'mail.example.com', 587, 'login@example.com')
                    ON CONFLICT DO NOTHING",
                    a.organization
                );
                database.run(server).await;
            } else {
                database.run("DELETE FROM mail_settings").await;
            }
            ask(&fixture, &a.member, app, now()).await;
            let asked = "SELECT person_id || ' ' || id FROM asked_access";
            let asked = database.value(asked).await;
            let (person, asked) = asked.split_once(' ').unwrap();
            let person = PersonId::from_uuid(person.parse().unwrap());
            let store = store.clone().with_mail(sends_mail);
            let done = store.pass_on_asking(person, asked.parse().unwrap(), now());
            done.await.unwrap();
            assert_eq!(letters(&fixture, a).await, expected);
        }
    }
}
