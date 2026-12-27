//! Asking for access and the answer (ticket 25b). What a person sees of it is kept apart from what their
//! organizations see: see `hallkeep_core::AskedFor`.

use hallkeep_core::{
    ADMINS_TOLD, ASKED_AGAIN_FROM, ASKING_LASTS, AccessId, AccessRequest, AccessRequestFilter,
    AccessRequestId, Acting, Actor, Answer, Answers, AppId, AskedFor, AskedId, AskingFailure, Asks,
    Event, Failure, Grant, Holder, JobId, Listed, MembershipId, Named, NewJob, No, OrganizationId,
    Page, PassesOn, Permission, PersonId, Ref, Role, Thing, ToTell, Whose, Work, may_ask,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::{listed, mention, missing, rows_of};
use crate::scope::{AsPerson, InOrganization, Tx};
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
        now: OffsetDateTime,
    ) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            // Of two presses at once, the second finds what the first has noted.
            hold(person).fetch_optional(tx.connection()).await?;
            if may_ask(&tx.asked_for().await?, app, now) {
                tx.note_asking(app, title, why, now).await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

impl Tx<AsPerson> {
    /// Without what is open to them by now, which their list of apps has.
    async fn asked_for(&mut self) -> Result<Vec<AskedFor>> {
        let rows = sqlx::query(
            "SELECT q.id, q.app_id, q.app_title::text, q.created_at, q.answered_at, q.reason
            FROM asked_access q
            WHERE q.person_id = $1 AND q.expires_at > now() AND NOT EXISTS (
                SELECT FROM memberships m
                JOIN access x ON x.organization_id = m.organization_id AND x.app_id = q.app_id
                JOIN apps a ON a.id = q.app_id AND a.disabled_at IS NULL
                WHERE m.person_id = $1 AND m.ended_at IS NULL AND (x.membership_id = m.id
                    OR x.group_id IN (SELECT i.group_id FROM group_members i
                        WHERE i.organization_id = m.organization_id AND i.membership_id = m.id)))
            ORDER BY q.created_at DESC, q.id DESC",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| {
            let answered_at: Option<OffsetDateTime> = row.try_get("answered_at")?;
            let reason = row.try_get("reason")?;
            Ok(AskedFor {
                id: AskedId::from_uuid(row.try_get("id")?),
                app: AppId::from_uuid(row.try_get("app_id")?),
                title: row.try_get("app_title")?,
                asked_at: row.try_get("created_at")?,
                no: answered_at.map(|at| No { at, reason }),
            })
        };
        rows.iter().map(read).collect()
    }

    /// The same for whatever the reason was that they were turned away: one row, and one job that looks what
    /// can come of it.
    async fn note_asking(
        &mut self,
        app: AppId,
        title: &str,
        why: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let person = PersonId::from_uuid(self.person());
        let id = AskedId::new();
        sqlx::query("DELETE FROM asked_access WHERE person_id = $1 AND app_id = $2")
            .bind(person.as_uuid())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        sqlx::query(
            "INSERT INTO asked_access (person_id, app_id, id, app_title, why, created_at, expires_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(person.as_uuid())
        .bind(app.as_uuid())
        .bind(id.as_uuid())
        .bind(title)
        .bind(why)
        .bind(now)
        .bind(now + ASKING_LASTS + ASKED_AGAIN_FROM)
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
        let taken: Option<(Uuid, Option<String>, OffsetDateTime)> = sqlx::query_as(
            "UPDATE asked_access SET passed_on_at = $3
            WHERE person_id = $1 AND id = $2 AND passed_on_at IS NULL AND answered_at IS NULL
            RETURNING app_id, why, created_at",
        )
        .bind(self.person())
        .bind(asked.as_uuid())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        let Some((app, why, created_at)) = taken else {
            return Ok(None);
        };
        let person = PersonId::from_uuid(self.person());
        let is_enabled = not_disabled(person)
            .fetch_optional(self.connection())
            .await?;
        let still_wanted = self.asked_for().await?.iter().any(|one| one.id == asked);
        let asked = Asked {
            app: AppId::from_uuid(app),
            why,
            created_at,
        };
        let goes_on =
            is_enabled == Some(true) && still_wanted && now < asked.created_at + ASKING_LASTS;
        Ok(goes_on.then_some(asked))
    }

    /// An organization has said no. They see that once no other can say yes any more: until then they wait.
    async fn told_no(
        &mut self,
        app: AppId,
        reason: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<()> {
        // Of two organizations that say no at once, the second sees that the first has.
        sqlx::query("SELECT FROM asked_access WHERE person_id = $1 AND app_id = $2 FOR UPDATE")
            .bind(self.person())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        sqlx::query(
            "UPDATE asked_access SET answered_at = $3, reason = $4
            WHERE person_id = $1 AND app_id = $2 AND answered_at IS NULL AND NOT EXISTS (
                SELECT FROM access_requests r
                WHERE r.person_id = $1 AND r.app_id = $2 AND r.expires_at > $3)",
        )
        .bind(self.person())
        .bind(app.as_uuid())
        .bind(now)
        .bind(reason)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// What somebody asked for, on its way to their organizations.
struct Asked {
    app: AppId,
    why: Option<String>,
    created_at: OffsetDateTime,
}

impl PassesOn for Store {
    async fn pass_on_asking(
        &self,
        person: PersonId,
        asked: AskedId,
        now: OffsetDateTime,
    ) -> Result<()> {
        // All organizations in one step: what was answered in the first is not asked again because the
        // second could not be reached.
        self.as_person(person, |tx| async move {
            let mut tx = tx.hold_places().await?;
            let Some(asked) = tx.take_to_pass_on(asked, now).await? else {
                return Ok((tx.anywhere(), ()));
            };
            let places = tx.own_places().await?;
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
        self.in_organization(organization, |mut tx| async move {
            let to_tell = tx.who_waits(admin, now).await?;
            Ok((tx, to_tell))
        })
        .await
    }
}

/// $1 is the organization, and $2 is now.
macro_rules! select_requests {
    ($rest:literal) => {
        concat!(
            "SELECT r.id, r.why, r.created_at, r.expires_at, r.person_id,
                m.id AS membership_id, m.name::text AS membership_name,
                p.id AS app_id, p.name::text AS app_name, p.title::text AS app_title
            FROM access_requests r
            JOIN memberships m ON m.organization_id = r.organization_id AND m.id = r.membership_id
            JOIN apps p ON p.id = r.app_id
            WHERE r.organization_id = $1 AND r.expires_at > $2 ",
            $rest
        )
    };
}

fn read(row: &PgRow) -> Result<AccessRequest> {
    Ok(AccessRequest {
        id: AccessRequestId::from_uuid(row.try_get("id")?),
        person: Named {
            id: MembershipId::from_uuid(row.try_get("membership_id")?),
            name: row.try_get("membership_name")?,
        },
        app: mention(row, ["app_id", "app_name", "app_title"], AppId::from_uuid)?,
        why: row.try_get("why")?,
        created_at: row.try_get("created_at")?,
        expires_at: row.try_get("expires_at")?,
    })
}

impl Tx<InOrganization> {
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
        let request = self.request(id, asked.created_at).await?.0;
        let event = Event::AccessAsked {
            member: request.person,
            app: request.app,
        };
        self.record(Actor::Person(membership), &event).await?;
        self.tell_admins(id, membership).await
    }

    /// One letter to each admin but whoever asks, if nobody else waits for them already.
    async fn tell_admins(&mut self, new: AccessRequestId, but: MembershipId) -> Result<()> {
        let sends_mail = self.sends_mail
            || sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM mail_settings WHERE organization_id = $1)",
            )
            .bind(self.organization())
            .fetch_one(self.connection())
            .await?;
        if !sends_mail {
            return Ok(());
        }
        let may = Role::ALL.into_iter();
        let may = may.filter(|role| role.may(Permission::ManageAccess));
        let may: Vec<_> = may.map(Role::as_str).collect();
        let admins: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT h.membership_id FROM roles r
            JOIN membership_roles h ON h.organization_id = r.organization_id AND h.role_id = r.id
            WHERE r.organization_id = $1 AND r.app_id IS NULL AND r.key::text = ANY($2)
                AND h.membership_id <> $3 AND NOT EXISTS (
                    SELECT FROM access_requests o
                    WHERE o.organization_id = $1 AND o.id <> $5 AND o.expires_at > now()
                        AND o.membership_id <> h.membership_id)
            ORDER BY h.membership_id LIMIT $4",
        )
        .bind(self.organization())
        .bind(&may)
        .bind(but.as_uuid())
        .bind(ADMINS_TOLD)
        .bind(new.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let organization = OrganizationId::from_uuid(self.organization());
        for admin in admins {
            self.queue(&NewJob {
                id: JobId::new(),
                whose: Whose::Organization(organization),
                app: None,
                // Where one waits for the mail server already, it says the same.
                key: format!("who waits, to {admin}"),
                work: Work::TellWhoWaits {
                    admin: MembershipId::from_uuid(admin),
                },
                sealed: None,
            })
            .await?;
        }
        Ok(())
    }

    async fn who_waits(
        &mut self,
        admin: MembershipId,
        now: OffsetDateTime,
    ) -> Result<Option<ToTell>> {
        let admin = self.person_here(admin).await?;
        let may = |role: &Role| role.may(Permission::ManageAccess);
        if admin.ended_at.is_some() || !admin.roles.iter().any(may) {
            return Ok(None);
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
            return Ok(None);
        };
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM access_requests
            WHERE organization_id = $1 AND expires_at > $2 AND membership_id <> $3",
        )
        .bind(self.organization())
        .bind(now)
        .bind(admin.id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let person: Uuid = sqlx::query_scalar(
            "SELECT person_id FROM memberships WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(admin.id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let is_theirs = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM person_emails WHERE person_id = $1
                AND address_key = lower($2 COLLATE \"C\") AND verified_at IS NOT NULL)",
        )
        .bind(person)
        .bind(admin.address.clone());
        if !self.ask_as(PersonId::from_uuid(person), is_theirs).await? {
            return Ok(None);
        }
        let title = sqlx::query_scalar("SELECT title::text FROM organizations WHERE id = $1");
        Ok(Some(ToTell {
            admin,
            organization: title
                .bind(self.organization())
                .fetch_one(self.connection())
                .await?,
            first: read(&first)?,
            waiting: waiting.unsigned_abs(),
        }))
    }

    /// With whose it is, which the organization is not shown.
    async fn request(
        &mut self,
        id: AccessRequestId,
        now: OffsetDateTime,
    ) -> Result<(AccessRequest, PersonId)> {
        let row = sqlx::query(select_requests!("AND r.id = $3"))
            .bind(self.organization())
            .bind(now)
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        let row = row.ok_or(missing(Thing::AccessRequest))?;
        let person = PersonId::from_uuid(row.try_get("person_id")?);
        Ok((read(&row)?, person))
    }

    /// Everything that an answer does, whoever gives it and by whichever way.
    async fn answer(
        mut self,
        by: &Acting,
        id: AccessRequestId,
        answer: &Answer,
        now: OffsetDateTime,
    ) -> Result<(Self, (AccessRequest, Option<Grant>))> {
        let (request, person) = self.request(id, now).await?;
        if self.on_the_word_of() == Some(person) {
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
        let event = Event::AccessDeclined {
            member: request.person.clone(),
            app: request.app.clone(),
        };
        self.record(by.actor(), &event).await?;
        let here = OrganizationId::from_uuid(self.organization());
        let mut own = self.as_person(person).await?;
        own.told_no(request.app.id, reason, now).await?;
        let tx = own.in_organization(here).await?;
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
                ORDER BY r.id LIMIT $4"
            ))
            .bind(tx.organization())
            .bind(now)
            .bind(page.after.map(AccessRequestId::as_uuid))
            .bind(rows_of(&page))
            .bind(filter.app.map(AppId::as_uuid))
            .bind(filter.person.map(MembershipId::as_uuid))
            .fetch_all(tx.connection())
            .await?;
            Ok((tx, listed(rows, page.limit, read)?))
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
            let request = tx.request(id, now).await?.0;
            Ok((tx, request))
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
