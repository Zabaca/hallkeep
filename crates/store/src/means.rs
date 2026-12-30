//! A person's passwords, second steps, codes and recovery (ticket 12).
//!
//! What counts once is used up by a single statement that says whether it still counted, so of any
//! number at the same moment one wins.

use std::collections::BTreeSet;

use hallkeep_core::{
    Acting, AppId, Attempt, CODE_LASTS, CameFrom, Changed, CodeFor, CodeToSend, CodesGone, Event,
    FIRST_LINK_LASTS, FIRST_STEP_LASTS, FirstStep, FullySignedIn, Has, JobId, KeptPasskey,
    KeptPassword, KeptTotp, LINK_LASTS, LetterToSignUp, MOST_LINKS, MailedCode, Means, MeansChange,
    MeansVersion, MembershipId, Method, NewJob, NewMeans, NotAllowed, Opens, OrganizationId,
    OwnAddress, OwnKey, OwnMeans, OwnPlace, Permission, PersonId, RecoverWith, Recovering,
    RecoveryRow, RequestId, SecondStep, SessionId, ShownBy, SignedInBy, StartedBy, Thing,
    ToRecover, TriedCode, UsedCode, WaysIn, highest, recovery_needs,
};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::called::{Called, name_in};
use crate::error::{Error, Result, Taken};
use crate::invitations::Holder;
use crate::manage::missing;
use crate::oidc::HAS_SHOWN;
use crate::scope::{AsPerson, System, Tx};
use crate::sessions::{hold, not_disabled, still_open};
use crate::sign_ups::SHOWN_LASTS;
use crate::tokens::Ended;
use crate::tries::{person as of_person, site};

/// For how long after a recovery was started it is written down that it was stopped. A letter is given up only
/// when a try fails after a day. The next try can be some hours after the last one before that, and the link
/// in it works for an hour more. The first letter to somebody whom a move brought works for longer, and this is
/// longer by as much.
const CAN_BE_UNDER_WAY: Duration = Duration::days(2);

/// Has nobody's id, for work that is done for someone who is not there.
pub(crate) fn nobody() -> PersonId {
    PersonId::from_uuid(Uuid::nil())
}

impl Means for Store {
    async fn who_is_known_there(&self, attempt: &Attempt<'_>) -> Result<Option<PersonId>> {
        self.known_there(attempt).await
    }

    async fn password_of(&self, address: &str) -> Result<KeptPassword> {
        self.system(System::FindPerson, |mut tx| async move {
            let person = tx.person_at(address).await?;
            let mut tx = tx.as_person(person.unwrap_or_else(nobody)).await?;
            // All at one moment, and all looked for also when there is nobody. The address can have been
            // taken back since.
            let row: (Option<String>, Option<i64>, bool) = sqlx::query_as(
                "SELECT (SELECT hash FROM passwords WHERE person_id = $1),
                    (SELECT means_version FROM people WHERE id = $1),
                    EXISTS (SELECT FROM person_emails WHERE person_id = $1
                        AND verified_at IS NOT NULL AND address_key = lower($2 COLLATE \"C\"))",
            )
            .bind(tx.person())
            .bind(address)
            .fetch_one(tx.connection())
            .await?;
            let (hash, version, is_theirs) = row;
            let kept = KeptPassword {
                person: person.filter(|_| is_theirs),
                hash: hash.filter(|_| is_theirs),
                version: MeansVersion::from_i64(version.unwrap_or_default()),
            };
            Ok((tx, kept))
        })
        .await
    }

    async fn hash_password_again(&self, person: PersonId, was: &str, becomes: &str) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            // `changed_at` stays: it is the same password. One that was brought here is in use from now on.
            sqlx::query(
                "UPDATE passwords SET hash = $3, unused_until = NULL
                WHERE person_id = $1 AND hash = $2",
            )
            .bind(tx.person())
            .bind(was)
            .bind(becomes)
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn person_at(&self, address: &str) -> Result<Option<(PersonId, MeansVersion)>> {
        let whose = |tx: Tx<System>| tx.whose_address(address);
        self.system(System::FindPerson, whose).await
    }

    async fn has(&self, person: PersonId) -> Result<Has> {
        self.as_person(person, |mut tx| async move {
            let has = tx.has().await?;
            Ok((tx, has))
        })
        .await
    }

    async fn keep_first_step(
        &self,
        browser: [u8; 32],
        step: &FirstStep,
        now: OffsetDateTime,
    ) -> Result<Uuid> {
        let id = Uuid::now_v7();
        let method = match step.by {
            SignedInBy::Password => Method::Password,
            _ => Method::EmailCode,
        };
        self.system(System::SignIn, |mut tx| async move {
            sqlx::query(
                "INSERT INTO first_steps (id, browser_hash, person_id, method, proven_at,
                    request_id, through, created_at, expires_at, means_version)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(id)
            .bind(browser.as_slice())
            .bind(step.person.as_uuid())
            .bind(method.as_str())
            .bind(step.proven_at)
            .bind(step.request.map(|id| id.as_uuid()))
            .bind(step.through.map(OrganizationId::as_uuid))
            .bind(now)
            .bind(now + FIRST_STEP_LASTS)
            .bind(step.version.as_i64())
            .execute(tx.connection())
            .await?;
            Ok((tx, id))
        })
        .await
    }

    async fn first_step(
        &self,
        id: Uuid,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<FirstStep>> {
        self.system(System::SignIn, |mut tx| async move {
            let row = sqlx::query(
                "SELECT person_id, method, proven_at, request_id, through, means_version
                FROM first_steps
                WHERE id = $1 AND browser_hash = $2 AND expires_at > $3",
            )
            .bind(id)
            .bind(browser.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some(row) = row else {
                return Ok((tx, None));
            };
            let method: String = row.try_get("method")?;
            let request: Option<Uuid> = row.try_get("request_id")?;
            let through: Option<Uuid> = row.try_get("through")?;
            let step = FirstStep {
                person: PersonId::from_uuid(row.try_get("person_id")?),
                by: if method == Method::Password.as_str() {
                    SignedInBy::Password
                } else {
                    SignedInBy::EmailCode
                },
                proven_at: row.try_get("proven_at")?,
                version: MeansVersion::from_i64(row.try_get("means_version")?),
                request: request.map(RequestId::from_uuid),
                through: through.map(OrganizationId::from_uuid),
            };
            Ok((tx, Some(step)))
        })
        .await
    }

    async fn take_first_step(
        &self,
        id: Uuid,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.system(System::SignIn, |mut tx| async move {
            let taken = sqlx::query(
                "DELETE FROM first_steps
                WHERE id = $1 AND browser_hash = $2 AND expires_at > $3",
            )
            .bind(id)
            .bind(browser.as_slice())
            .bind(now)
            .execute(tx.connection())
            .await?;
            Ok((tx, taken.rows_affected() == 1))
        })
        .await
    }

    async fn totp(&self, person: PersonId) -> Result<Option<KeptTotp>> {
        self.as_person(person, |mut tx| async move {
            let row: Option<(Uuid, Vec<u8>)> = sqlx::query_as(
                "SELECT id, sealed FROM second_steps
                WHERE person_id = $1 AND kind = 'totp' AND confirmed_at IS NOT NULL
                ORDER BY created_at DESC, id DESC LIMIT 1",
            )
            .bind(tx.person())
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, row.map(|(id, sealed)| KeptTotp { id, sealed })))
        })
        .await
    }

    async fn begun_totp(&self, by: &FullySignedIn) -> Result<Option<KeptTotp>> {
        self.as_person(by.person(), |mut tx| async move {
            let row: Option<(Uuid, Vec<u8>)> = sqlx::query_as(
                "SELECT id, sealed FROM second_steps
                WHERE person_id = $1 AND session_id = $2 AND kind = 'totp' AND confirmed_at IS NULL
                ORDER BY created_at DESC, id DESC LIMIT 1",
            )
            .bind(tx.person())
            .bind(by.session().as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, row.map(|(id, sealed)| KeptTotp { id, sealed })))
        })
        .await
    }

    async fn use_totp(
        &self,
        person: PersonId,
        id: Uuid,
        half_minute: i64,
    ) -> Result<Option<MeansVersion>> {
        self.as_person(person, |mut tx| async move {
            let used: Option<i64> = sqlx::query_scalar(
                "UPDATE second_steps SET last_step = $3
                WHERE person_id = $1 AND id = $2 AND kind = 'totp' AND confirmed_at IS NOT NULL
                    AND (last_step IS NULL OR last_step < $3)
                RETURNING (SELECT means_version FROM people WHERE id = $1)",
            )
            .bind(tx.person())
            .bind(id)
            .bind(half_minute)
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, used.map(MeansVersion::from_i64)))
        })
        .await
    }

    async fn use_recovery_code(
        &self,
        person: PersonId,
        code: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<MeansVersion>> {
        self.as_person(person, |mut tx| async move {
            let used: Option<i64> = sqlx::query_scalar(
                "UPDATE second_steps SET used_at = $3
                WHERE person_id = $1 AND kind = 'recovery_code' AND code_hash = $2
                    AND used_at IS NULL
                RETURNING (SELECT means_version FROM people WHERE id = $1)",
            )
            .bind(tx.person())
            .bind(code.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, used.map(MeansVersion::from_i64)))
        })
        .await
    }

    async fn keep_code(
        &self,
        code: &MailedCode,
        job: &NewJob,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let asked_from = &code.person.map_or_else(|| site(from), of_person);
        self.system(System::SignIn, |mut tx| async move {
            sqlx::query(
                "INSERT INTO email_codes (id, browser_hash, person_id, address, purpose, sealed,
                    created_at, expires_at, app_id, account_id)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
            )
            .bind(code.id)
            .bind(code.browser.as_slice())
            .bind(code.person.map(PersonId::as_uuid))
            .bind(&code.address)
            .bind(code.purpose.as_str())
            .bind(&code.sealed)
            .bind(now)
            .bind(now + CODE_LASTS)
            .bind(code.app.map(AppId::as_uuid))
            .bind(code.account)
            .execute(tx.connection())
            .await?;
            tx.queue_from(job, asked_from).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn try_code(
        &self,
        id: Uuid,
        browser: [u8; 32],
        purpose: CodeFor,
        now: OffsetDateTime,
    ) -> Result<Option<TriedCode>> {
        self.system(System::SignIn, |mut tx| async move {
            type Row = (String, Option<Uuid>, Option<Uuid>, Vec<u8>);
            let row: Option<Row> = sqlx::query_as(
                "UPDATE email_codes SET tries = tries + 1
                WHERE id = $1 AND browser_hash = $2 AND purpose = $3 AND tries < 5
                    AND used_at IS NULL AND expires_at > $4
                RETURNING address::text, person_id, app_id, sealed",
            )
            .bind(id)
            .bind(browser.as_slice())
            .bind(purpose.as_str())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let tried = row.map(|(address, person, app, sealed)| TriedCode {
                address,
                person: person.map(PersonId::from_uuid),
                app: app.map(AppId::from_uuid),
                sealed,
            });
            Ok((tx, tried))
        })
        .await
    }

    async fn use_code(&self, id: Uuid, now: OffsetDateTime) -> Result<Option<UsedCode>> {
        self.system(System::SignIn, |mut tx| async move {
            let address: Option<String> = sqlx::query_scalar(
                "UPDATE email_codes SET used_at = $2, shown_until = $3
                WHERE id = $1 AND used_at IS NULL AND expires_at > $2
                RETURNING address::text",
            )
            .bind(id)
            .bind(now)
            .bind(now + SHOWN_LASTS)
            .fetch_optional(tx.connection())
            .await?;
            let Some(address) = address else {
                return Ok((tx.as_person(nobody()).await?, None));
            };
            // Whatever takes the address back uses up its codes, and waits for this one. So it is not
            // somebody else's yet, who has not typed it.
            let tx = tx.enter(System::FindPerson).await?;
            let (tx, whose) = tx.whose_address(&address).await?;
            Ok((tx, Some(UsedCode { whose })))
        })
        .await
    }

    async fn own_means(&self, person: PersonId) -> Result<OwnMeans> {
        self.as_person(person, |mut tx| async move {
            let has = tx.has().await?;
            let passkeys = tx.own_passkeys().await?;
            let addresses = tx.own_addresses().await?;
            let (Called(name), recovered_at): (Called, Option<OffsetDateTime>) =
                sqlx::query_as("SELECT name::text, recovered_at FROM people WHERE id = $1")
                    .bind(tx.person())
                    .fetch_one(tx.connection())
                    .await?;
            let codes_made_at = tx.codes_made_at().await?;
            let belongs_to = tx.belongs_to().await?;
            let titles: Vec<(Uuid, Called)> = sqlx::query_as(
                "SELECT o.id, o.title::text FROM organizations o
                JOIN memberships m ON m.organization_id = o.id
                WHERE m.person_id = $1 AND m.ended_at IS NULL ORDER BY o.title",
            )
            .bind(tx.person())
            .fetch_all(tx.connection())
            .await?;
            let place = |(id, Called(title)): (Uuid, Called)| {
                let mut rows = belongs_to.iter();
                let row = rows.find(|row| row.organization.as_uuid() == id)?;
                let rules = row.rules.clone();
                Some(OwnPlace { title, rules })
            };
            let places = titles.into_iter().filter_map(place).collect();
            let means = OwnMeans {
                name,
                has,
                passkeys,
                addresses,
                belongs_to,
                places,
                codes_made_at,
                recovered_at,
            };
            Ok((tx, means))
        })
        .await
    }

    async fn leave_address_out(
        &self,
        person: PersonId,
        session: SessionId,
        app: AppId,
    ) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            hold(person).fetch_optional(tx.connection()).await?;
            // In another tab it may have been replaced already.
            if let Some(last) = tx.last_session(session).await? {
                sqlx::query(
                    "UPDATE sessions SET address_left_out = address_left_out || $3
                    WHERE person_id = $1 AND id = $2 AND $3 <> ALL (address_left_out)",
                )
                .bind(person.as_uuid())
                .bind(last.as_uuid())
                .bind(app.as_uuid())
                .execute(tx.connection())
                .await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn change_means(
        &self,
        by: &FullySignedIn,
        change: &MeansChange,
        now: OffsetDateTime,
    ) -> Result<Changed> {
        let (person, session) = (by.person(), by.session());
        let changed = self.as_person(person, |mut tx| async move {
            let removes_passkey = matches!(change, MeansChange::RemovePasskey { .. });
            if removes_passkey {
                tx = tx.hold_where_named().await?;
            }
            // Of two that take something away at once, the second waits here, and then counts what
            // the first has left.
            hold(person).fetch_optional(tx.connection()).await?;
            let enabled = not_disabled(person).fetch_optional(tx.connection()).await?;
            let open = still_open(person, session);
            let open = open.fetch_optional(tx.connection()).await?;
            if enabled != Some(true) || open != Some(true) {
                return Ok((tx, Changed::SessionOver));
            }
            if removes_passkey && tx.has().await?.passkeys == 1 {
                let is_last;
                (tx, is_last) = tx.last_named_owner().await?;
                if is_last {
                    return Ok((tx, Changed::LastNamedOwner));
                }
            }
            let changed = tx.change_means(change, session, now).await?;
            Ok(match change {
                MeansChange::VerifyAddress { address, to } => {
                    (tx.say_theirs(address, to).await?.0, changed)
                }
                MeansChange::SayAddress { address, to } if changed != Changed::Gone => {
                    let (tx, is_said) = tx.say_theirs(address, &[*to]).await?;
                    (tx, if is_said { changed } else { Changed::Gone })
                }
                _ => (tx, changed),
            })
        });
        match changed.await {
            Err(Error::Taken(Taken::Address)) => Ok(Changed::Taken),
            changed => changed,
        }
    }

    async fn ask_recovery(&self, job: &NewJob, from: Option<CameFrom>) -> Result<()> {
        let asked_from = &site(from);
        self.system(System::SignIn, |mut tx| async move {
            tx.queue_from(job, asked_from).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn start_recovery(
        &self,
        by: &Acting,
        member: MembershipId,
        job: &NewJob,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.change(by, Permission::StartRecovery, |mut tx, judged| async move {
            let found = tx.member(member).await?;
            let whom = found.ok_or_else(|| missing(Thing::Person))?;
            // It stands in for their second step, because someone else says who they are.
            if tx.is_on_the_word_of(whom.person) {
                return Err(NotAllowed::OwnRecovery.into());
            }
            // Someone who helps with recoveries begins none for whoever has more to say here.
            if !judged.reaches(highest(&whom.held)) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            // By the address that the organization shows. Where the letter goes is not for it to know.
            tx.has_room_for_recovery(member, now).await?;
            // An agent asks for its organization, which goes in turn with people and networks.
            let own = PersonId::from_uuid(by.organization().as_uuid());
            let asked_from = of_person(tx.made_by().unwrap_or(own));
            tx.queue_from(job, &asked_from).await?;
            let event = Event::RecoveryStarted { member: whom.name };
            tx.record(by.actor(), &event).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn stop_recovery(
        &self,
        by: &Acting,
        member: MembershipId,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.take_away(by, Permission::StartRecovery, |mut tx, own| async move {
            let found = tx.member(member).await?;
            let whom = found.ok_or_else(|| missing(Thing::Person))?;
            // Or a helper could keep an owner out. A key goes by its role, whoever made it, and nobody has more
            // to say than they have themselves: so whoever is there may stop what others began for them.
            if !own.reaches(highest(&whom.held)) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            // By the log, as it is shown. What waits or was sent would tell whether they have an address.
            let under_way = tx.recovery_under_way(member, now, CAN_BE_UNDER_WAY);
            let under_way = under_way.await?;
            let organization = by.organization();
            // The letter first. Whoever is sending it holds the job while the link is kept, so either
            // that link is found below, or none is kept any more.
            let mut jobs = tx.enter(System::Jobs).await?;
            sqlx::query(
                "UPDATE jobs SET done_at = $3 WHERE done_at IS NULL AND kind = 'send_recovery'
                    AND line >= 'send_recovery ' AND line < 'send_recovery!'
                    AND data #>> '{started,organization}' = $1::uuid::text
                    AND data #>> '{started,membership}' = $2::uuid::text",
            )
            .bind(organization.as_uuid())
            .bind(member.as_uuid())
            .bind(now)
            .execute(jobs.connection())
            .await?;
            let mut own = jobs.as_person(whom.person).await?;
            sqlx::query(
                "UPDATE recovery_links SET used_at = $3
                WHERE person_id = $1 AND started_in = $2 AND used_at IS NULL",
            )
            .bind(own.person())
            .bind(organization.as_uuid())
            .bind(now)
            .execute(own.connection())
            .await?;
            let mut tx = own.in_organization(organization).await?;
            if under_way.is_some() {
                let event = Event::RecoveryStopped { member: whom.name };
                tx.record(by.actor(), &event).await?;
            }
            Ok((tx, (), Ended::no_access()))
        })
        .await
    }

    async fn recovering(
        &self,
        link: [u8; 32],
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<Recovering>> {
        self.system(System::FindPerson, |mut tx| async move {
            let person: Option<Uuid> = sqlx::query_scalar(
                "SELECT person_id FROM recovery_links
                WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2",
            )
            .bind(link.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            // Without a link there is no person either, and none has the id zero.
            let mut tx = tx
                .as_person(PersonId::from_uuid(person.unwrap_or_default()))
                .await?;
            let Some(mut found) = tx.recovering(&link, &browser, now).await? else {
                return Ok((tx, None));
            };
            if tx.is_printed(&link).await? {
                (tx, found.opens) = tx.closed_to_owners(false).await?;
            }
            Ok((tx, Some(found)))
        })
        .await
    }

    async fn own_keys(&self, person: PersonId, now: OffsetDateTime) -> Result<Vec<OwnKey>> {
        self.as_person(person, |tx| tx.own_keys(false, now)).await
    }

    async fn shown_in_recovery(
        &self,
        link: [u8; 32],
        browser: [u8; 32],
        person: PersonId,
        step: SecondStep,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.as_person(person, |mut tx| async move {
            let shown = sqlx::query(
                "UPDATE recovery_links SET browser_hash = $3, shown = $4
                WHERE person_id = $1 AND token_hash = $2 AND used_at IS NULL AND expires_at > $5",
            )
            .bind(tx.person())
            .bind(link.as_slice())
            .bind(browser.as_slice())
            .bind(match step {
                SecondStep::Totp => "totp",
                SecondStep::RecoveryCode => "recovery_code",
            })
            .bind(now)
            .execute(tx.connection())
            .await?;
            Ok((tx, shown.rows_affected() == 1))
        })
        .await
    }

    async fn recover(
        &self,
        recovery: &RecoverWith,
        now: OffsetDateTime,
    ) -> Result<Option<MeansVersion>> {
        let person = recovery.person;
        self.as_person(person, |mut tx| async move {
            tx = tx.hold_places().await?;
            hold(person).fetch_optional(tx.connection()).await?;
            let found = tx
                .recovering(&recovery.link, &recovery.browser, now)
                .await?;
            // It is judged again here, whatever the pages did.
            let Some(found) = found.filter(|found| found.needs.is_none()) else {
                return Ok((tx, None));
            };
            // Whoever came as them since the page was made would otherwise stay, and nobody have asked.
            let keeps_old = recovery.keeps_old;
            let Some(keeps_old) = keeps_old.or_else(|| found.has_nothing_before().then_some(true))
            else {
                return Ok((tx, None));
            };
            if !tx.use_recovery_link(&recovery.link, now).await? {
                return Ok((tx, None));
            }
            let is_password = recovery.means.is_password();
            if !keeps_old {
                tx.remove_all("passkeys", &Event::PasskeyRemoved).await?;
                tx.remove_all("passwords", &Event::PasswordRemoved).await?;
                tx.take_accounts_off().await?;
                // Before the sessions, as when someone is disabled, and also those that would outlast
                // signing out.
                sqlx::query("SELECT end_admissions_of($1, NULL)")
                    .bind(tx.person())
                    .execute(tx.connection())
                    .await?;
                // Whoever was signed in as them can have made a key, and others with that.
                (tx, _) = tx.own_keys(true, now).await?;
            }
            if found.takes_away(is_password, keeps_old) {
                tx.end_other_sessions(None, now).await?;
            }
            tx.forget_begun_steps().await?;
            if found.loses_step(is_password, keeps_old) {
                tx.remove_second_step(CodesGone::Recovered).await?;
            } else if !keeps_old {
                // They have the app in their hand, and who has the codes is not known.
                tx.remove_codes(CodesGone::Recovered).await?;
            }
            match &recovery.means {
                NewMeans::Passkey(passkey) => {
                    let domain: String = sqlx::query_scalar("SELECT passkey_domain FROM issuers")
                        .fetch_one(tx.connection())
                        .await?;
                    tx.add_passkey(&domain, passkey, now).await?;
                }
                NewMeans::Password(hash) => tx.set_password(hash, now).await?,
            }
            sqlx::query("UPDATE people SET recovered_at = $2 WHERE id = $1")
                .bind(tx.person())
                .bind(now)
                .execute(tx.connection())
                .await?;
            tx.has_come(now).await?;
            tx.record(None, None, &Event::Recovered).await?;
            if tx.is_printed(&recovery.link).await? {
                (tx, _) = tx.closed_to_owners(true).await?;
            }
            if let Some(letter) = &recovery.letter {
                tx.queue(letter).await?;
            }
            let version = tx.means_version().await?;
            Ok((tx, Some(version)))
        })
        .await
    }
}

/// What sending needs.
impl Store {
    /// The code to send. None when it was used meanwhile, or can hardly be typed any more.
    pub async fn code_to_send(&self, id: Uuid, now: OffsetDateTime) -> Result<Option<CodeToSend>> {
        self.system(System::SignIn, |mut tx| async move {
            let row = sqlx::query(
                "SELECT address::text, purpose, sealed, expires_at, app_id, account_id FROM email_codes
                WHERE id = $1 AND used_at IS NULL AND expires_at > $2",
            )
            .bind(id)
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some(row) = row else {
                return Ok((tx, None));
            };
            let to: String = row.try_get("address")?;
            let purpose: String = row.try_get("purpose")?;
            let verifies = purpose == CodeFor::Verify.as_str();
            let app: Option<Uuid> = row.try_get("app_id")?;
            let mut code = CodeToSend {
                sealed: row.try_get("sealed")?,
                expires_at: row.try_get("expires_at")?,
                purpose: CodeFor::Verify,
                is_taken: true,
                has_somebody: true,
                signs_up: None,
                joins: None,
                to,
            };
            if let Some(account) = row.try_get::<Option<Uuid>, _>("account_id")? {
                let of = "SELECT organization_id FROM outside_begun WHERE id = $1";
                let of = sqlx::query_scalar(of).bind(account);
                let of = OrganizationId::from_uuid(of.fetch_one(tx.connection()).await?);
                let mut tx = tx.in_organization(of).await?;
                let title = sqlx::query_scalar("SELECT title::text FROM organizations WHERE id = $1");
                let title = title.bind(tx.organization());
                let Called(title) = title.fetch_one(tx.connection()).await?;
                code.purpose = CodeFor::Join;
                code.joins = Some(title);
                return Ok((tx.enter(System::SignIn).await?, Some(code)));
            }
            if verifies {
                // The page looked whether it is one that they may show, and whatever takes the address
                // away ends the code.
                return Ok((tx, Some(code)));
            }
            let mut tx = tx.enter(System::FindPerson).await?;
            // The same is asked where nobody has the address: none has the id zero.
            let person = tx.person_at(&code.to).await?;
            let person = person.unwrap_or_else(nobody);
            let mut tx = tx.as_person(person).await?;
            let enabled = not_disabled(person).fetch_optional(tx.connection()).await?;
            let belongs_to = tx.belongs_to().await?;
            code.purpose = CodeFor::SignIn;
            code.is_taken = belongs_to
                .iter()
                .any(|row| row.rules.methods.contains(&Method::EmailCode));
            // As a second thing beside a password it counts wherever they belong.
            let has = tx.has().await?;
            code.is_taken |= has.password_since.is_some() && !has.second_step;
            code.has_somebody = enabled == Some(true);
            let Some(app) = app else {
                return Ok((tx.enter(System::SignIn).await?, Some(code)));
            };
            // Whoever signs up gets a letter in any case, or the mail server could tell who is known.
            let tx = tx.enter(System::FindPerson).await?;
            let (tx, holder) = tx.holder(&code.to).await?;
            code.purpose = CodeFor::SignUp;
            let is_known = holder == Holder::Stays;
            code.is_taken = !is_known || (code.has_somebody && code.is_taken);
            code.has_somebody = true;
            let mut tx = tx.enter(System::FindApp).await?;
            let title = sqlx::query_scalar("SELECT title::text FROM apps WHERE id = $1");
            let Called(to) = title.bind(app).fetch_one(tx.connection()).await?;
            code.signs_up = Some(LetterToSignUp { to, is_known });
            Ok((tx, Some(code)))
        })
        .await
    }

    /// Who is to be sent a recovery link, with what it would be short of. None when nobody is: there is
    /// no such person, no address was shown to be theirs, or enough links wait for them already. Those
    /// that strangers asked for and those of each organization are counted apart, so that nobody uses up
    /// what an admin starts. What `job` sent before does not count, since it is about to send another.
    pub async fn to_recover(
        &self,
        address: Option<&str>,
        started: Option<StartedBy>,
        job: JobId,
        now: OffsetDateTime,
    ) -> Result<Option<ToRecover>> {
        self.system(System::FindPerson, |mut tx| async move {
            let (person, wanted) = match (address, started) {
                (Some(address), None) => (tx.person_at(address).await?, address.to_owned()),
                (None, Some(by)) => {
                    let mut there = tx.in_organization(by.organization).await?;
                    // One that they have not said to be theirs counts for nothing. Whoever wrote it could
                    // read where the letter goes, and so whether they have shown it elsewhere.
                    let member: Option<(Uuid, String)> = sqlx::query_as(
                        "SELECT person_id, CASE WHEN address_said THEN address::text ELSE '' END
                        FROM memberships
                        WHERE organization_id = $1 AND id = $2 AND ended_at IS NULL",
                    )
                    .bind(there.organization())
                    .bind(by.membership.as_uuid())
                    .fetch_optional(there.connection())
                    .await?;
                    tx = there.enter(System::FindPerson).await?;
                    let (person, address) = member.unzip();
                    (person.map(PersonId::from_uuid), address.unwrap_or_default())
                }
                _ => (None, String::new()),
            };
            // The same is asked where there is nobody: none has the id zero.
            let person = person.unwrap_or_else(nobody);
            let mut tx = tx.as_person(person).await?;
            // The one that was asked for, if it is shown to be theirs, or else another of theirs.
            let found: Option<(String, Called)> = sqlx::query_as(
                "SELECT e.address::text, p.name::text FROM person_emails e
                JOIN people p ON p.id = e.person_id
                WHERE e.person_id = $1 AND e.verified_at IS NOT NULL AND p.disabled_at IS NULL
                    AND (SELECT count(*) FROM recovery_links l WHERE l.person_id = $1
                        AND l.used_at IS NULL AND l.expires_at > $3 AND l.sent_at IS NOT NULL
                        AND l.started_in IS NOT DISTINCT FROM $5
                        AND l.job_id IS DISTINCT FROM $6) < $4
                ORDER BY e.address_key <> lower($2 COLLATE \"C\"), e.verified_at,
                    e.id LIMIT 1",
            )
            .bind(tx.person())
            .bind(&wanted)
            .bind(now)
            .bind(MOST_LINKS)
            .bind(started.map(|by| by.organization.as_uuid()))
            .bind(job.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let mut recovery = tx.recovery_row(None, now).await?;
            match started {
                Some(by) => _ = recovery.vouched_by.insert(by.organization),
                None => recovery.vouched_by.clear(),
            }
            let (belongs_to, has) = (tx.belongs_to().await?, tx.has().await?);
            // Only by an admin's word. Whoever asks at the sign-in page can be anybody.
            let is_first = started.is_some() && tx.may_come_by_letter().await?;
            // Whoever came since does not need it any more.
            let found = found.filter(|_| is_first || !started.is_some_and(|by| by.unless_come));
            let to = found.map(|(address, Called(name))| ToRecover {
                person,
                address,
                name,
                needs: recovery_needs(&belongs_to, &has, &recovery),
                lasts: if is_first {
                    FIRST_LINK_LASTS
                } else {
                    LINK_LASTS
                },
            });
            Ok((tx.enter(System::FindPerson).await?, to))
        })
        .await
    }

    /// Keeps the hash of a link that is about to be sent, so that it works when the letter comes. It
    /// counts among those that wait once [`Jobs::letters_done`] says that it was sent: while the mail server is away each try
    /// makes another, and nobody has those. False when it is not to be sent, because the recovery was stopped
    /// meanwhile.
    pub async fn add_link_to_send(
        &self,
        link: [u8; 32],
        to: &ToRecover,
        started_in: Option<OrganizationId>,
        job: JobId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.system(System::Jobs, |mut tx| async move {
            // Held until the link is kept: see `stop_recovery`.
            let is_over: Option<bool> =
                sqlx::query_scalar("SELECT done_at IS NOT NULL FROM jobs WHERE id = $1 FOR SHARE")
                    .bind(job.as_uuid())
                    .fetch_optional(tx.connection())
                    .await?;
            if is_over == Some(true) {
                return Ok((tx, false));
            }
            sqlx::query(
                "INSERT INTO recovery_links
                    (token_hash, person_id, created_at, expires_at, sent_to, started_in, job_id)
                VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(link.as_slice())
            .bind(to.person.as_uuid())
            .bind(now)
            .bind(now + to.lasts)
            .bind(&to.address)
            .bind(started_in.map(OrganizationId::as_uuid))
            .bind(job.as_uuid())
            .execute(tx.connection())
            .await?;
            Ok((tx, true))
        })
        .await
    }

    /// Where no link is made, as much is written in its place, and as often: whoever writes waits for the
    /// disk, and others wait with them.
    pub async fn add_no_link(&self, job: JobId) -> Result<()> {
        self.system(System::Jobs, |mut tx| async move {
            sqlx::query("SELECT done_at IS NOT NULL FROM jobs WHERE id = $1 FOR SHARE")
                .bind(job.as_uuid())
                .fetch_optional(tx.connection())
                .await?;
            sqlx::query("UPDATE jobs SET last_error = last_error WHERE id = $1")
                .bind(job.as_uuid())
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        })
        .await
    }
}

impl Tx<System> {
    /// Only in the scope that finds people, which sees no address that nobody has shown to be theirs.
    pub(crate) async fn person_at(&mut self, address: &str) -> Result<Option<PersonId>> {
        let person: Option<Uuid> = sqlx::query_scalar(
            "SELECT person_id FROM person_emails
            WHERE verified_at IS NOT NULL
                AND address_key = lower($1 COLLATE \"C\")",
        )
        .bind(address)
        .fetch_optional(self.connection())
        .await?;
        Ok(person.map(PersonId::from_uuid))
    }

    /// The same with their number, for whoever shows that they read what is sent there.
    pub(crate) async fn whose_address(
        mut self,
        address: &str,
    ) -> Result<(Tx<AsPerson>, Option<(PersonId, MeansVersion)>)> {
        let person = self.person_at(address).await?;
        let mut tx = self.as_person(person.unwrap_or_else(nobody)).await?;
        // It can have been taken back since, so it is looked at again together with the number.
        let version: Option<i64> = sqlx::query_scalar(
            "SELECT means_version FROM people WHERE id = $1 AND EXISTS (
                SELECT FROM person_emails WHERE person_id = $1 AND verified_at IS NOT NULL
                    AND address_key = lower($2 COLLATE \"C\"))",
        )
        .bind(tx.person())
        .bind(address)
        .fetch_optional(tx.connection())
        .await?;
        Ok((tx, person.zip(version.map(MeansVersion::from_i64))))
    }
}

/// What a person has to sign in with. The one place that finds it, for their own pages and for whatever
/// asks whether someone can still get in. The scope has to be theirs.
pub(crate) async fn has(
    connection: &mut PgConnection,
    person: PersonId,
    sends_mail: bool,
) -> Result<Has> {
    let row = sqlx::query(
        "SELECT
            (SELECT count(*) FROM passkeys WHERE person_id = $1
                AND passkey_domain = (SELECT passkey_domain FROM issuers)) AS passkeys,
            (SELECT changed_at FROM passwords WHERE person_id = $1) AS password_since,
            EXISTS (SELECT FROM second_steps WHERE person_id = $1 AND kind = 'totp'
                AND confirmed_at IS NOT NULL) AS second_step,
            (SELECT count(*) FROM second_steps WHERE person_id = $1
                AND kind = 'recovery_code' AND used_at IS NULL) AS recovery_codes,
            EXISTS (SELECT FROM person_emails WHERE person_id = $1
                AND verified_at IS NOT NULL) AS address,
            EXISTS (SELECT FROM person_emails WHERE person_id = $1 AND verified_at IS NULL)
                OR EXISTS (SELECT FROM memberships m WHERE m.person_id = $1 AND m.ended_at IS NULL
                    AND NOT EXISTS (SELECT FROM person_emails e WHERE e.person_id = $1
                        AND e.address_key = m.address_key))
                AS not_shown",
    )
    .bind(person.as_uuid())
    .fetch_one(connection)
    .await?;
    let count = |name| {
        let count: i64 = row.try_get(name)?;
        Ok::<_, Error>(usize::try_from(count).unwrap_or_default())
    };
    let address = row.try_get("address")?;
    Ok(Has {
        passkeys: count("passkeys")?,
        password_since: row.try_get("password_since")?,
        second_step: row.try_get("second_step")?,
        recovery_codes: count("recovery_codes")?,
        address,
        gets_codes: address && sends_mail,
        to_show: sends_mail && row.try_get("not_shown")?,
    })
}

impl Tx<AsPerson> {
    /// Notes that they said to these organizations that an address is theirs. Whether one of them shows it of
    /// them. It is done in the scope of both, as joining is: the database takes it from nobody else. Of an
    /// address that was changed meanwhile it says nothing.
    async fn say_theirs(self, address: &str, to: &[OrganizationId]) -> Result<(Self, bool)> {
        let person = PersonId::from_uuid(self.person());
        let mut own = self;
        let shown_by: Vec<Uuid> = sqlx::query_scalar(
            "SELECT organization_id FROM memberships WHERE person_id = $1 AND ended_at IS NULL
                AND address_key = lower($2 COLLATE \"C\") AND organization_id = ANY ($3)
            ORDER BY organization_id",
        )
        .bind(person.as_uuid())
        .bind(address)
        .bind(to.iter().map(|one| one.as_uuid()).collect::<Vec<_>>())
        .fetch_all(own.connection())
        .await?;
        let mut is_said = false;
        for organization in shown_by {
            let organization = OrganizationId::from_uuid(organization);
            let mut both = own.joining(organization, person).await?;
            let said = sqlx::query(
                "UPDATE memberships SET address_said = true
                WHERE organization_id = $1 AND person_id = $2 AND ended_at IS NULL
                    AND address_key = lower($3 COLLATE \"C\")",
            )
            .bind(organization.as_uuid())
            .bind(person.as_uuid())
            .bind(address)
            .execute(both.connection())
            .await?;
            if said.rows_affected() == 1 {
                is_said = true;
                // From now on their apps there may be told it.
                both.begin_finds(organization.as_uuid(), None, None).await?;
            }
            own = both.as_person(person).await?;
        }
        Ok((own, is_said))
    }

    pub(crate) async fn has(&mut self) -> Result<Has> {
        let (person, sends_mail) = (PersonId::from_uuid(self.person()), self.sends_mail);
        has(self.connection(), person, sends_mail).await
    }

    /// The addresses that are theirs or could be: those that are known of them, and those that their
    /// organizations show.
    async fn own_addresses(&mut self) -> Result<Vec<OwnAddress>> {
        let known: Vec<(Uuid, String, bool, bool)> = sqlx::query_as(
            "SELECT id, address::text, verified_at IS NOT NULL, given FROM person_emails
            WHERE person_id = $1 ORDER BY id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let mut all: Vec<_> = known
            .into_iter()
            .map(|(id, address, is_verified, is_given)| OwnAddress {
                id,
                address,
                is_verified,
                is_given,
                shown_by: Vec::new(),
            })
            .collect();
        let shown: Vec<(Uuid, String, Uuid, Called, bool)> = sqlx::query_as(
            "SELECT m.id, m.address::text, o.id, o.title::text, m.address_said FROM memberships m
            JOIN organizations o ON o.id = m.organization_id
            WHERE m.person_id = $1 AND m.ended_at IS NULL ORDER BY o.title, m.id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        for (id, address, organization, Called(title), is_said) in shown {
            let title = ShownBy {
                organization: OrganizationId::from_uuid(organization),
                title,
                is_said,
            };
            let mut same = all.iter_mut();
            if let Some(same) = same.find(|one| one.address.eq_ignore_ascii_case(&address)) {
                same.shown_by.push(title);
            } else {
                all.push(OwnAddress {
                    id,
                    address,
                    is_verified: false,
                    is_given: false,
                    shown_by: vec![title],
                });
            }
        }
        Ok(all)
    }

    /// Those that work here.
    async fn own_passkeys(&mut self) -> Result<Vec<KeptPasskey>> {
        let passkeys = sqlx::query(
            "SELECT id, name::text, created_at, last_used_at FROM passkeys
            WHERE person_id = $1 AND passkey_domain = (SELECT passkey_domain FROM issuers)
            ORDER BY created_at, id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let passkey = |row: &PgRow| {
            Ok(KeptPasskey {
                id: row.try_get("id")?,
                name: name_in(row, "name")?,
                created_at: row.try_get("created_at")?,
                last_used_at: row.try_get("last_used_at")?,
            })
        };
        passkeys.iter().map(passkey).collect()
    }

    /// All that lets somebody in as them.
    pub(crate) async fn ways_in(&mut self) -> Result<WaysIn> {
        let (password_since, step_since, codes_made_at) = sqlx::query_as(
            "SELECT (SELECT changed_at FROM passwords WHERE person_id = $1),
                (SELECT max(confirmed_at) FROM second_steps
                    WHERE person_id = $1 AND kind = 'totp'),
                (SELECT max(created_at) FROM second_steps
                    WHERE person_id = $1 AND kind = 'recovery_code' AND used_at IS NULL)",
        )
        .bind(self.person())
        .fetch_one(self.connection())
        .await?;
        let addresses = sqlx::query_as(
            "SELECT id, address::text FROM person_emails
            WHERE person_id = $1 AND verified_at IS NOT NULL ORDER BY id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        Ok(WaysIn {
            passkeys: self.own_passkeys().await?,
            password_since,
            step_since,
            codes_made_at,
            addresses,
            accounts: self.own_accounts().await?,
        })
    }

    /// Takes away what somebody who joins an organization did not say is theirs, behind [`hold`]. Their other
    /// sessions are ended before.
    pub(crate) async fn lose(
        mut self,
        lost: &[&Opens],
        session: SessionId,
        now: OffsetDateTime,
    ) -> Result<Self> {
        for one in lost {
            match one {
                Opens::Passkey(passkey) => self.remove_passkey(passkey.id).await?,
                Opens::Password { .. } => {
                    let gone = Event::PasswordRemoved;
                    self.remove_all("passwords", &gone).await?;
                }
                Opens::SecondStep { .. } => {
                    self.remove_second_step(CodesGone::Joined).await?;
                }
                Opens::RecoveryCodes { .. } => self.remove_codes(CodesGone::Joined).await?,
                Opens::Address { address, .. } => {
                    self = self.take_back(address, Some(session), now).await?;
                    self.gives_no_more(address, now).await?;
                }
                Opens::Account(account) => self.take_account_off(account).await?,
            }
        }
        Ok(self)
    }

    async fn remove_passkey(&mut self, id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM passkeys WHERE person_id = $1 AND id = $2")
            .bind(self.person())
            .bind(id)
            .execute(self.connection())
            .await?;
        self.record(None, None, &Event::PasskeyRemoved).await
    }

    /// With its recovery codes.
    async fn remove_second_step(&mut self, why: CodesGone) -> Result<()> {
        self.remove_codes(why).await?;
        let gone = Event::SecondStepRemoved;
        self.remove_all("second_steps", &gone).await
    }

    async fn remove_codes(&mut self, why: CodesGone) -> Result<()> {
        if self.delete_codes().await? {
            let gone = Event::RecoveryCodesRemoved { why };
            self.record(None, None, &gone).await?;
        }
        Ok(())
    }

    /// Whether one was among them that still worked.
    async fn delete_codes(&mut self) -> Result<bool> {
        let worked: Vec<bool> = sqlx::query_scalar(
            "DELETE FROM second_steps WHERE person_id = $1 AND kind = 'recovery_code'
            RETURNING used_at IS NULL",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        Ok(worked.contains(&true))
    }

    async fn codes_made_at(&mut self) -> Result<Option<OffsetDateTime>> {
        let made_at = sqlx::query_scalar(
            "SELECT max(created_at) FROM second_steps
            WHERE person_id = $1 AND kind = 'recovery_code'",
        )
        .bind(self.person())
        .fetch_one(self.connection())
        .await?;
        Ok(made_at)
    }

    /// Sets the person's password, or changes it. The hash is made before, since that takes long. It
    /// opens nothing by itself, and says nothing of who may do it: that is for the caller.
    ///
    /// The one before says nothing any more, not even beside something else: whoever knew it can be the
    /// reason. So it is taken out of what was proven, and none is begun with it later: see [`MeansVersion`].
    pub(crate) async fn set_password(&mut self, hash: &str, now: OffsetDateTime) -> Result<()> {
        sqlx::query("DELETE FROM session_proofs WHERE person_id = $1 AND method = 'password'")
            .bind(self.person())
            .execute(self.connection())
            .await?;
        sqlx::query(
            "INSERT INTO passwords (person_id, hash, changed_at) VALUES ($1, $2, $3)
            ON CONFLICT (person_id) DO UPDATE SET hash = $2, changed_at = $3, unused_until = NULL",
        )
        .bind(self.person())
        .bind(hash)
        .bind(now)
        .execute(self.connection())
        .await?;
        self.record(None, None, &Event::PasswordSet).await
    }

    async fn change_means(
        &mut self,
        change: &MeansChange,
        session: SessionId,
        now: OffsetDateTime,
    ) -> Result<Changed> {
        let has = self.has().await?;
        let belongs_to = self.belongs_to().await?;
        let lets_in = |has: Has| has.lets_them_in(&belongs_to);
        // What went, unless nothing did.
        let gone = match change {
            MeansChange::RenamePasskey { id, name } => {
                let renamed =
                    sqlx::query("UPDATE passkeys SET name = $3 WHERE person_id = $1 AND id = $2")
                        .bind(self.person())
                        .bind(id)
                        .bind(name)
                        .execute(self.connection())
                        .await?;
                let is_there = renamed.rows_affected() == 1;
                return if is_there {
                    self.done().await
                } else {
                    Ok(Changed::Gone)
                };
            }
            MeansChange::RemovePasskey { id } => {
                let there: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT FROM passkeys WHERE person_id = $1 AND id = $2)",
                )
                .bind(self.person())
                .bind(id)
                .fetch_one(self.connection())
                .await?;
                if !there {
                    return Ok(Changed::Gone);
                }
                let left = Has {
                    passkeys: has.passkeys.saturating_sub(1),
                    ..has
                };
                if !lets_in(left) {
                    return Ok(Changed::LastWayIn);
                }
                self.remove_passkey(*id).await?;
                true
            }
            MeansChange::SetPassword { hash } => {
                self.set_password(hash, now).await?;
                has.password_since.is_some()
            }
            MeansChange::RemovePassword => {
                if has.password_since.is_none() {
                    return Ok(Changed::Gone);
                }
                let left = Has {
                    password_since: None,
                    ..has
                };
                if !lets_in(left) {
                    return Ok(Changed::LastWayIn);
                }
                self.remove_all("passwords", &Event::PasswordRemoved)
                    .await?;
                true
            }
            // They have just shown means of their own, so it is not their last way in. Where the organization
            // takes nothing else, they connect it again.
            MeansChange::TakeAccountOff { id } => {
                let accounts = self.own_accounts().await?;
                let Some(account) = accounts.iter().find(|one| one.id == *id) else {
                    return Ok(Changed::Gone);
                };
                self.take_account_off(account).await?;
                true
            }
            MeansChange::BeginTotp { id, sealed } => {
                self.begin_totp(*id, sealed, session, now).await?;
                return self.done().await;
            }
            MeansChange::ConfirmTotp {
                id,
                half_minute,
                codes,
            } => {
                if !self.confirm_totp(*id, *half_minute, session, now).await? {
                    return Ok(Changed::Gone);
                }
                if has.second_step {
                    self.record(None, None, &Event::SecondStepRemoved).await?;
                }
                self.record(None, None, &Event::SecondStepSet).await?;
                self.replace_codes(codes, now).await?;
                has.second_step
            }
            MeansChange::RemoveSecondStep => {
                if !has.second_step {
                    return Ok(Changed::Gone);
                }
                let left = Has {
                    second_step: false,
                    ..has
                };
                if !lets_in(left) {
                    return Ok(Changed::LastWayIn);
                }
                self.remove_second_step(CodesGone::StepRemoved).await?;
                true
            }
            MeansChange::NewRecoveryCodes { codes, replaces } => {
                if !has.second_step {
                    return Ok(Changed::Gone);
                }
                if self.codes_made_at().await? != *replaces {
                    return Ok(Changed::DoneBefore);
                }
                self.replace_codes(codes, now).await?;
                self.next_means_version().await?;
                return self.done().await;
            }
            // Saying it is done by the caller, in another scope. It counts once it is shown to be theirs.
            MeansChange::SayAddress { address, .. } => {
                let has_shown = sqlx::query_scalar(HAS_SHOWN)
                    .bind(self.person())
                    .bind(address);
                let has_shown: bool = has_shown.fetch_one(self.connection()).await?;
                return if has_shown {
                    self.done().await
                } else {
                    Ok(Changed::Gone)
                };
            }
            MeansChange::VerifyAddress { address, .. } => {
                // Whoever showed it themselves gave it, whoever wrote it down first.
                self.gives(address).await?;
                sqlx::query(
                    "UPDATE person_emails SET verified_at = coalesce(verified_at, $3)
                    WHERE person_id = $1 AND address_key = lower($2 COLLATE \"C\")",
                )
                .bind(self.person())
                .bind(address)
                .bind(now)
                .execute(self.connection())
                .await?;
                return self.done().await;
            }
        };
        if gone {
            self.end_other_sessions(Some(session), now).await?;
        }
        self.done().await
    }

    async fn done(&mut self) -> Result<Changed> {
        Ok(Changed::Done(self.means_version().await?))
    }

    async fn begin_totp(
        &mut self,
        id: Uuid,
        sealed: &[u8],
        session: SessionId,
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query(
            "DELETE FROM second_steps
            WHERE person_id = $1 AND kind = 'totp' AND confirmed_at IS NULL AND session_id = $2",
        )
        .bind(self.person())
        .bind(session.as_uuid())
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO second_steps (id, person_id, kind, sealed, created_at, session_id)
            VALUES ($1, $2, 'totp', $3, $4, $5)",
        )
        .bind(id)
        .bind(self.person())
        .bind(sealed)
        .bind(now)
        .bind(session.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whatever second steps were begun and not shown to work: whoever began one has seen its key.
    async fn forget_begun_steps(&mut self) -> Result<()> {
        sqlx::query(
            "DELETE FROM second_steps
            WHERE person_id = $1 AND kind = 'totp' AND confirmed_at IS NULL",
        )
        .bind(self.person())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// False when that one was begun anew meanwhile, or confirmed, or belongs to another session.
    async fn confirm_totp(
        &mut self,
        id: Uuid,
        half_minute: i64,
        session: SessionId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let confirmed = sqlx::query(
            "UPDATE second_steps SET confirmed_at = $4, last_step = $3, session_id = NULL
            WHERE person_id = $1 AND id = $2 AND kind = 'totp' AND confirmed_at IS NULL
                AND session_id = $5",
        )
        .bind(self.person())
        .bind(id)
        .bind(half_minute)
        .bind(now)
        .bind(session.as_uuid())
        .execute(self.connection())
        .await?;
        if confirmed.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query("DELETE FROM second_steps WHERE person_id = $1 AND kind = 'totp' AND id <> $2")
            .bind(self.person())
            .bind(id)
            .execute(self.connection())
            .await?;
        Ok(true)
    }

    async fn replace_codes(&mut self, codes: &[[u8; 32]], now: OffsetDateTime) -> Result<()> {
        self.delete_codes().await?;
        let ids: Vec<_> = codes.iter().map(|_| Uuid::now_v7()).collect();
        let codes: Vec<_> = codes.iter().map(|code| code.to_vec()).collect();
        sqlx::query(
            "INSERT INTO second_steps (id, person_id, kind, code_hash, created_at)
            SELECT one.id, $1, 'recovery_code', one.hash, $4
            FROM unnest($2::uuid[], $3::bytea[]) AS one (id, hash)",
        )
        .bind(self.person())
        .bind(ids)
        .bind(codes)
        .bind(now)
        .execute(self.connection())
        .await?;
        // One of the old codes may have been shown on the page of a link.
        self.end_recovery_links(now).await?;
        self.record(None, None, &Event::RecoveryCodesMade).await
    }

    /// Ends the links that wait. A second step that was typed on the page of one was typed with what the
    /// person had then.
    async fn end_recovery_links(&mut self, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE recovery_links SET used_at = $2 WHERE person_id = $1 AND used_at IS NULL",
        )
        .bind(self.person())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// All of the person's in one of the tables that hold what they sign in with. It is written down
    /// once, if there was any.
    async fn remove_all(&mut self, table: &'static str, event: &Event) -> Result<()> {
        let sql = match table {
            "passkeys" => "DELETE FROM passkeys WHERE person_id = $1",
            "passwords" => "DELETE FROM passwords WHERE person_id = $1",
            _ => "DELETE FROM second_steps WHERE person_id = $1",
        };
        let removed = sqlx::query(sql)
            .bind(self.person())
            .execute(self.connection())
            .await?;
        if removed.rows_affected() > 0 {
            self.record(None, None, event).await?;
        }
        Ok(())
    }

    pub(crate) async fn means_version(&mut self) -> Result<MeansVersion> {
        let version = sqlx::query_scalar("SELECT means_version FROM people WHERE id = $1")
            .bind(self.person())
            .fetch_one(self.connection())
            .await?;
        Ok(MeansVersion::from_i64(version))
    }

    /// Whether what was held against this still counts, since nothing was taken away after it. Only behind
    /// a lock that whoever takes something away waits for, and in a statement after it.
    pub(crate) async fn still_counts(&mut self, version: MeansVersion) -> Result<bool> {
        let counts = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM people WHERE id = $1 AND means_version = $2)",
        )
        .bind(self.person())
        .bind(version.as_i64());
        Ok(counts.fetch_one(self.connection()).await?)
    }

    /// For whatever takes away or replaces something that they sign in with, behind [`hold`]. What a later
    /// version adds to that has to raise it too, from its first copy on: a copy of an older one does not.
    pub(crate) async fn next_means_version(&mut self) -> Result<()> {
        sqlx::query("UPDATE people SET means_version = means_version + 1 WHERE id = $1")
            .bind(self.person())
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Whoever got in with what was taken away is out, and so is whoever is halfway in, by a link or with
    /// a second step that they began. `but` is the session it was done in, or the one that took its place
    /// since. Gives whether one was still open.
    pub(crate) async fn end_other_sessions(
        &mut self,
        but: Option<SessionId>,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.next_means_version().await?;
        self.end_recovery_links(now).await?;
        self.forget_begun_steps().await?;
        let but = match but {
            Some(id) => self.last_session(id).await?,
            None => None,
        };
        let were_open: Vec<bool> = sqlx::query_scalar(
            "UPDATE sessions SET revoked_at = $3 WHERE id = ANY (ARRAY(
                SELECT id FROM sessions
                WHERE person_id = $1 AND revoked_at IS NULL AND id IS DISTINCT FROM $2
                ORDER BY id FOR UPDATE))
            RETURNING expires_at > $3",
        )
        .bind(self.person())
        .bind(but.map(SessionId::as_uuid))
        .bind(now)
        .fetch_all(self.connection())
        .await?;
        Ok(were_open.contains(&true))
    }

    /// Whether they are signed in anywhere but in this session.
    pub(crate) async fn signed_in_elsewhere(&mut self, session: SessionId) -> Result<bool> {
        let is_open = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM sessions WHERE person_id = $1 AND id <> $2
                AND revoked_at IS NULL AND expires_at > now())",
        )
        .bind(self.person())
        .bind(session.as_uuid());
        Ok(is_open.fetch_one(self.connection()).await?)
    }

    /// How a recovery with this link came about. Without a link, one that is about to be sent.
    async fn recovery_row(
        &mut self,
        link: Option<(&[u8; 32], &[u8; 32])>,
        now: OffsetDateTime,
    ) -> Result<RecoveryRow> {
        let vouched_by: Vec<Uuid> = sqlx::query_scalar(
            "SELECT started_in FROM recovery_links WHERE person_id = $1 AND used_at IS NULL
                AND expires_at > $2 AND started_in IS NOT NULL",
        )
        .bind(self.person())
        .bind(now)
        .fetch_all(self.connection())
        .await?;
        let vouched_by = vouched_by.into_iter().map(OrganizationId::from_uuid);
        let mut recovery = RecoveryRow {
            vouched_by: vouched_by.collect::<BTreeSet<_>>(),
            ..RecoveryRow::default()
        };
        if let Some((link, browser)) = link {
            let row: Option<(bool, bool, Option<String>)> = sqlx::query_as(
                "SELECT sent_to IS NULL, started_in IS NOT NULL,
                    CASE WHEN browser_hash = $3 THEN shown END
                FROM recovery_links WHERE person_id = $1 AND token_hash = $2",
            )
            .bind(self.person())
            .bind(link.as_slice())
            .bind(browser.as_slice())
            .fetch_optional(self.connection())
            .await?;
            if let Some((printed, is_started, shown)) = row {
                recovery.printed = printed;
                // A stranger who reads another mailbox of theirs may have asked for this one, and an
                // admin's word is not about that.
                if !is_started {
                    recovery.vouched_by.clear();
                }
                recovery.shown = shown.map(|shown| match shown.as_str() {
                    "totp" => SecondStep::Totp,
                    _ => SecondStep::RecoveryCode,
                });
            }
        }
        Ok(recovery)
    }

    /// Whether the letter that an admin starts for them now may be good for days.
    async fn may_come_by_letter(&mut self) -> Result<bool> {
        let may = sqlx::query_scalar("SELECT may_come_by_letter($1)").bind(self.person());
        Ok(may.fetch_one(self.connection()).await?)
    }

    /// Whether a link was made at the machine itself, and not sent to anybody.
    async fn is_printed(&mut self, link: &[u8; 32]) -> Result<bool> {
        let printed = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM recovery_links
                WHERE person_id = $1 AND token_hash = $2 AND sent_to IS NULL)",
        )
        .bind(self.person())
        .bind(link.as_slice())
        .fetch_one(self.connection())
        .await?;
        Ok(printed)
    }

    /// The titles of the organizations that they own and that no owner gets into, themselves included with
    /// whatever they could set up, such as a passkey. With `open` each takes a passkey too from now on, by the word of whoever made
    /// the link at the machine. Then their organizations have to be held.
    async fn closed_to_owners(mut self, open: bool) -> Result<(Self, Vec<String>)> {
        let person = PersonId::from_uuid(self.person());
        let has = self.has().await?;
        let places = self.own_places().await?;
        let (mut tx, mut closed) = (self.anywhere(), Vec::new());
        for (organization, _, title) in places {
            let mut there = tx.in_organization(organization).await?;
            if there.keeps_out_owner(person, &has).await? {
                if open {
                    there.take_passkeys_too().await?;
                }
                closed.push(title);
            }
            tx = there.anywhere();
        }
        Ok((tx.as_person(person).await?, closed))
    }

    /// Whom a link is for, if it works and they are the person of this scope.
    async fn recovering(
        &mut self,
        link: &[u8; 32],
        browser: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<Recovering>> {
        let row: Option<(Called, Option<String>, bool)> = sqlx::query_as(
            "SELECT p.name::text, coalesce(l.sent_to::text, (
                    SELECT e.address::text FROM person_emails e
                    WHERE e.person_id = p.id AND e.verified_at IS NOT NULL
                    ORDER BY e.verified_at, e.id LIMIT 1)), l.sent_to IS NULL
            FROM recovery_links l JOIN people p ON p.id = l.person_id
            WHERE l.person_id = $1 AND l.token_hash = $2 AND l.used_at IS NULL
                AND l.expires_at > $3 AND p.disabled_at IS NULL
                AND (l.sent_to IS NULL OR l.created_at > $4 OR may_come_by_letter($1))
                AND (l.sent_to IS NULL OR EXISTS (
                    SELECT FROM person_emails e WHERE e.person_id = p.id
                        AND e.verified_at IS NOT NULL
                        AND e.address_key = lower(l.sent_to COLLATE \"C\")))",
        )
        .bind(self.person())
        .bind(link.as_slice())
        .bind(now)
        // One that lasts longer does so only while they may still come by it.
        .bind(now - LINK_LASTS)
        .fetch_optional(self.connection())
        .await?;
        let Some((Called(name), address, printed)) = row else {
            return Ok(None);
        };
        // The machine hands out links for owners alone.
        if printed && self.name_of_owner().await?.is_none() {
            return Ok(None);
        }
        let recovery = self.recovery_row(Some((link, browser)), now).await?;
        let (belongs_to, has) = (self.belongs_to().await?, self.has().await?);
        let mut rules = belongs_to.iter().map(|row| &row.rules);
        let needs = recovery_needs(&belongs_to, &has, &recovery);
        Ok(Some(Recovering {
            person: PersonId::from_uuid(self.person()),
            name,
            address,
            accounts: if needs.is_none() {
                self.own_accounts().await?
            } else {
                Vec::new()
            },
            needs,
            shown: recovery.shown,
            takes_password: rules.any(|rules| rules.methods.contains(&Method::Password)),
            opens: Vec::new(),
            is_first: self.may_come_by_letter().await?,
            has,
        }))
    }
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests;
