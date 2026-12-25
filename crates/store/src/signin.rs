//! What the sign-in pages keep and read, before and after it is known who is there, and the links
//! that the machine itself hands out.

use hallkeep_core::{
    Actor, AppId, Event, FullySignedIn, Home, HomePlace, Installation, IssuerId, LINK_LASTS,
    MembershipId, Mention, Named, NewInstallation, NewPasskey, OrganizationId, PendingRequest,
    PersonId, REQUEST_LASTS, REQUESTS_IN_ALL, REQUESTS_OF_A_BROWSER, Refused, RequestId, Role,
    RoleId, STEP_LASTS, Session, SignInRefusal, SignIns, StepId,
};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::error::{Error, Result};
use crate::manage::mention;
use crate::scope::{AsPerson, InOrganization, Joining, System, Tx};
use crate::sessions::still_open;

/// An owner who can be recovered, as the operator is shown them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub name: String,
    pub address: String,
    pub organization: String,
}

/// What came of asking for a recovery link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// The link's hash was stored for this owner.
    Made(Owner),
    /// Not one owner but these, or none of them has the address that was given.
    Which(Vec<Owner>),
}

impl SignIns for Store {
    async fn installation(&self) -> Result<Option<Installation>> {
        self.system(System::Setup, |mut tx| async move {
            let installation = tx.installation().await?;
            Ok((tx, installation))
        })
        .await
    }

    async fn setup_link_works(&self, link: [u8; 32], now: OffsetDateTime) -> Result<bool> {
        self.system(System::Setup, |mut tx| async move {
            let works = sqlx::query_scalar(
                "SELECT NOT EXISTS (SELECT FROM issuers) AND EXISTS (
                    SELECT FROM setup_links
                    WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2)",
            )
            .bind(link.as_slice())
            .bind(now)
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, works))
        })
        .await
    }

    async fn set_up(
        &self,
        link: [u8; 32],
        new: &NewInstallation,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.system(System::Setup, |mut tx| async move {
            // Of two at once, the second waits here and then finds an issuer.
            tx.lock("issuers").await?;
            if tx.installation().await?.is_some() || !tx.use_setup_link(&link, now).await? {
                return Ok((tx, false));
            }
            let organization = Mention {
                id: OrganizationId::new(),
                name: short_name(&new.organization),
                title: new.organization.clone(),
            };
            tx.create_installation(new, &organization).await?;

            let mut tx = tx.in_organization(organization.id).await?;
            let owner = tx.create_roles().await?;
            let id = organization.id;
            let event = Event::OrganizationMade { organization };
            tx.record(Actor::Operator, &event).await?;

            let mut tx = tx.joining(id, new.person).await?;
            let membership = tx.join_as_new_person(new, now).await?;

            let mut tx = tx.as_person(new.person).await?;
            tx.add_passkey(&new.passkey_domain, &new.passkey, now)
                .await?;

            let mut tx = tx.in_organization(id).await?;
            let to = Named {
                id: membership,
                name: new.name.clone(),
            };
            tx.make_first_owner(to, owner).await?;
            Ok((tx.enter(System::Setup).await?, true))
        })
        .await
    }

    async fn recovering(
        &self,
        link: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<(PersonId, String)>> {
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
            let person = PersonId::from_uuid(person.unwrap_or_default());
            let mut tx = tx.as_person(person).await?;
            let name = tx.name_of_owner().await?;
            Ok((tx, name.map(|name| (person, name))))
        })
        .await
    }

    async fn recover(
        &self,
        link: [u8; 32],
        person: PersonId,
        passkey: &NewPasskey,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.as_person(person, |mut tx| async move {
            if tx.name_of_owner().await?.is_none() || !tx.use_recovery_link(&link, now).await? {
                return Ok((tx, false));
            }
            let domain: String = sqlx::query_scalar("SELECT passkey_domain FROM issuers")
                .fetch_one(tx.connection())
                .await?;
            tx.add_passkey(&domain, passkey, now).await?;
            Ok((tx, true))
        })
        .await
    }

    async fn passkey(
        &self,
        person: PersonId,
        domain: &str,
        credential_id: &[u8],
    ) -> Result<Option<String>> {
        self.as_person(person, |mut tx| async move {
            let passkey = sqlx::query_scalar(
                "SELECT credential::text FROM passkeys
                WHERE person_id = $1 AND passkey_domain = $2 AND credential_id = $3",
            )
            .bind(tx.person())
            .bind(domain)
            .bind(credential_id)
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, passkey))
        })
        .await
    }

    async fn passkey_ids(&self, person: PersonId, domain: &str) -> Result<Vec<Vec<u8>>> {
        self.as_person(person, |mut tx| async move {
            let ids = sqlx::query_scalar(
                "SELECT credential_id FROM passkeys
                WHERE person_id = $1 AND passkey_domain = $2 ORDER BY id",
            )
            .bind(tx.person())
            .bind(domain)
            .fetch_all(tx.connection())
            .await?;
            Ok((tx, ids))
        })
        .await
    }

    async fn add_passkey(
        &self,
        by: &FullySignedIn,
        domain: &str,
        passkey: &NewPasskey,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.as_person(by.person(), |mut tx| async move {
            // Whoever ends the session or disables the person waits, and those who did are seen here.
            let open = still_open(by.person(), by.session());
            let still = tx.hold_enabled().await?
                && open.fetch_optional(tx.connection()).await? == Some(true);
            if still {
                tx.add_passkey(domain, passkey, now).await?;
            }
            Ok((tx, still))
        })
        .await
    }

    async fn passkey_used(
        &self,
        person: PersonId,
        credential_id: &[u8],
        was: &str,
        becomes: &str,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.as_person(person, |mut tx| async move {
            let used = sqlx::query(
                "UPDATE passkeys SET credential = $4::jsonb, last_used_at = $5
                WHERE person_id = $1 AND credential_id = $2 AND credential = $3::jsonb",
            )
            .bind(tx.person())
            .bind(credential_id)
            .bind(was)
            .bind(becomes)
            .bind(now)
            .execute(tx.connection())
            .await?;
            Ok((tx, used.rows_affected() == 1))
        })
        .await
    }

    async fn keep_step(
        &self,
        browser: [u8; 32],
        data: &str,
        now: OffsetDateTime,
    ) -> Result<StepId> {
        let id = StepId::new();
        self.system(System::SignIn, |mut tx| async move {
            sqlx::query(
                "INSERT INTO passkey_steps (id, browser_hash, data, expires_at)
                VALUES ($1, $2, $3::jsonb, $4)",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(data)
            .bind(now + STEP_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx, id))
        })
        .await
    }

    async fn take_step(
        &self,
        id: StepId,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<String>> {
        self.system(System::SignIn, |mut tx| async move {
            let data = sqlx::query_scalar(
                "DELETE FROM passkey_steps
                WHERE id = $1 AND browser_hash = $2 AND expires_at > $3
                RETURNING data::text",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, data))
        })
        .await
    }

    async fn keep_request(
        &self,
        browser: [u8; 32],
        also: &[[u8; 32]],
        request: &PendingRequest,
        now: OffsetDateTime,
    ) -> Result<RequestId> {
        let id = RequestId::new();
        let browsers = also.iter().chain([&browser]);
        let browsers: Vec<_> = browsers.map(<[u8; 32]>::as_slice).collect();
        let others = i64::try_from(REQUESTS_OF_A_BROWSER)
            .unwrap_or(i64::MAX)
            .saturating_sub(1);
        let browsers = &browsers;
        self.system(System::SignIn, |mut tx| async move {
            // An id begins with its time, so these are the oldest.
            sqlx::query(
                "DELETE FROM pending_requests WHERE id IN (
                    SELECT id FROM pending_requests WHERE browser_hash = ANY($1)
                    ORDER BY id DESC OFFSET $2)",
            )
            .bind(browsers)
            .bind(others)
            .execute(tx.connection())
            .await?;
            // Those at once do not see each other, so it can be a few more.
            let full: bool = sqlx::query_scalar(
                "SELECT count(*) >= $1 FROM (SELECT FROM pending_requests LIMIT $1) AS waiting",
            )
            .bind(i64::from(REQUESTS_IN_ALL))
            .fetch_one(tx.connection())
            .await?;
            if full {
                return Err(Error::TooManyWaiting);
            }
            sqlx::query(
                "INSERT INTO pending_requests
                    (id, browser_hash, app_id, app_title, app_name, continue_at, data, expires_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8)",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(request.app.as_ref().map(|app| app.id.as_uuid()))
            .bind(request.app.as_ref().map(|app| app.title.as_str()))
            .bind(request.app.as_ref().map(|app| app.name.as_str()))
            .bind(&request.continue_at)
            .bind(&request.data)
            .bind(now + REQUEST_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx, id))
        })
        .await
    }

    async fn request(
        &self,
        id: RequestId,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<PendingRequest>> {
        self.system(System::SignIn, |mut tx| async move {
            let row = sqlx::query(
                "SELECT app_id, app_name::text, app_title::text, continue_at, data::text
                FROM pending_requests WHERE id = $1 AND browser_hash = $2 AND expires_at > $3",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some(row) = row else {
                return Ok((tx, None));
            };
            let app: Option<Uuid> = row.try_get("app_id")?;
            let names = ["app_id", "app_name", "app_title"];
            let app = app.map(|_| mention(&row, names, AppId::from_uuid));
            let request = PendingRequest {
                app: app.transpose()?,
                continue_at: row.try_get("continue_at")?,
                data: row.try_get("data")?,
            };
            Ok((tx, Some(request)))
        })
        .await
    }

    async fn home(&self, session: &Session) -> Result<Home> {
        self.as_person(session.person, |mut tx| async move {
            let home = tx.home(session).await?;
            Ok((tx, home))
        })
        .await
    }

    async fn sign_in_refused(
        &self,
        person: Option<PersonId>,
        why: SignInRefusal,
        reference: &str,
    ) -> Result<()> {
        let event = &Event::SignInRefused { why };
        let Some(person) = person else {
            return self
                .system(System::SignIn, |mut tx| async move {
                    tx.record_for(reference, event).await?;
                    Ok((tx, ()))
                })
                .await;
        };
        self.as_person(person, |mut tx| async move {
            tx.record(None, Some(reference), event).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn app_refused(
        &self,
        person: PersonId,
        app: &Mention<AppId>,
        refused: &Refused,
        reference: &str,
    ) -> Result<()> {
        let event = &Event::AppRefused {
            app: app.clone(),
            reason: refused.reason.clone(),
        };
        self.as_person(person, |mut tx| async move {
            for place in &refused.places {
                tx.record(Some(*place), Some(reference), event).await?;
            }
            if refused.places.is_empty() {
                tx.record(None, Some(reference), event).await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

/// What is done at the machine itself, and by the program on its own.
impl Store {
    /// Keeps the hash of a new setup link. False when setup has been done, and then there is none.
    /// An older link goes on working until its hour is over, since another copy may have shown it.
    pub async fn add_setup_link(&self, link: [u8; 32], now: OffsetDateTime) -> Result<bool> {
        self.system(System::Setup, |mut tx| async move {
            let added = sqlx::query(
                "INSERT INTO setup_links (token_hash, expires_at)
                SELECT $1, $2 WHERE NOT EXISTS (SELECT FROM issuers)",
            )
            .bind(link.as_slice())
            .bind(now + LINK_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx, added.rows_affected() == 1))
        })
        .await
    }

    /// Keeps the hash of a link with which an owner makes a new passkey, and says so in the log of
    /// every organization they own. `address` is needed when there are several owners.
    pub async fn add_recovery_link(
        &self,
        address: Option<&str>,
        link: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Recovery> {
        self.system(System::Operator, |mut tx| async move {
            let owners = tx.owners().await?;
            let meant = |owner: &&FoundOwner| {
                address.is_none_or(|address| owner.shown.address.eq_ignore_ascii_case(address))
            };
            let mut found = owners.iter().filter(meant);
            let one = found
                .next()
                .filter(|one| found.all(|other| other.person == one.person));
            let Some(one) = one else {
                let all = owners.into_iter().map(|owner| owner.shown).collect();
                return Ok((tx, Recovery::Which(all)));
            };
            sqlx::query(
                "INSERT INTO recovery_links (token_hash, person_id, expires_at)
                VALUES ($1, $2, $3)",
            )
            .bind(link.as_slice())
            .bind(one.person.as_uuid())
            .bind(now + LINK_LASTS)
            .execute(tx.connection())
            .await?;
            for place in owners.iter().filter(|owner| owner.person == one.person) {
                let mut inside = tx.in_organization(place.organization).await?;
                let event = Event::RecoveryLinkMade {
                    owner: Named {
                        id: place.membership,
                        name: place.shown.name.clone(),
                    },
                };
                inside.record(Actor::Operator, &event).await?;
                tx = inside.enter(System::Operator).await?;
            }
            Ok((tx, Recovery::Made(one.shown.clone())))
        })
        .await
    }

    /// Removes links, passkey steps, requests, codes and what was created once, when their time is
    /// over, and says how many.
    pub async fn remove_expired(&self) -> Result<u64> {
        self.system(System::Upkeep, |mut tx| async move {
            let mut removed = 0;
            for sql in [
                "DELETE FROM setup_links WHERE expires_at < now()",
                "DELETE FROM recovery_links WHERE expires_at < now()",
                "DELETE FROM passkey_steps WHERE expires_at < now()",
                "DELETE FROM pending_requests WHERE expires_at < now()",
                "DELETE FROM created_once WHERE expires_at < now()",
                // Its policy says when nothing that came of one can still be in use.
                "DELETE FROM auth_codes WHERE expires_at < now()",
                // 10b
                "DELETE FROM tries WHERE kept_until < now()",
                // 12
                "DELETE FROM email_codes WHERE expires_at < now()",
                "DELETE FROM first_steps WHERE expires_at < now()",
                // Its policy names those that were begun and never shown to work.
                "DELETE FROM second_steps",
                // 15
                "DELETE FROM front_sessions WHERE expires_at < now()",
                // 16
                "DELETE FROM plans WHERE expires_at < now()",
                // 17
                "DELETE FROM approvals WHERE expires_at < now()",
                // 18
                "DELETE FROM sign_in_steps WHERE expires_at < now()",
            ] {
                removed += sqlx::query(sql)
                    .execute(tx.connection())
                    .await?
                    .rows_affected();
            }
            Ok((tx, removed))
        })
        .await
    }

    /// Whether a query comes back.
    pub async fn answers(&self) -> Result<()> {
        self.system(System::Setup, |mut tx| async move {
            sqlx::query("SELECT FROM issuers")
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        })
        .await
    }
}

struct FoundOwner {
    person: PersonId,
    organization: OrganizationId,
    membership: MembershipId,
    shown: Owner,
}

impl Tx<System> {
    async fn installation(&mut self) -> Result<Option<Installation>> {
        let row: Option<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT origin, passkey_domain, (
                SELECT min(title::text) FROM organizations HAVING count(*) = 1)
            FROM issuers ORDER BY id LIMIT 1",
        )
        .fetch_optional(self.connection())
        .await?;
        Ok(
            row.map(|(issuer, passkey_domain, organization)| Installation {
                issuer,
                passkey_domain,
                organization,
            }),
        )
    }

    async fn use_setup_link(&mut self, link: &[u8; 32], now: OffsetDateTime) -> Result<bool> {
        let used = sqlx::query(
            "UPDATE setup_links SET used_at = $2
            WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2",
        )
        .bind(link.as_slice())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(used.rows_affected() == 1)
    }

    async fn create_installation(
        &mut self,
        new: &NewInstallation,
        organization: &Mention<OrganizationId>,
    ) -> Result<()> {
        sqlx::query("INSERT INTO issuers (id, origin, passkey_domain) VALUES ($1, $2, $3)")
            .bind(IssuerId::new().as_uuid())
            .bind(&new.issuer)
            .bind(&new.passkey_domain)
            .execute(self.connection())
            .await?;
        sqlx::query("INSERT INTO organizations (id, name, title) VALUES ($1, $2, $3)")
            .bind(organization.id.as_uuid())
            .bind(&organization.name)
            .bind(&organization.title)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Every owner of every organization, who has not left and is not disabled.
    async fn owners(&mut self) -> Result<Vec<FoundOwner>> {
        let rows = sqlx::query(
            "SELECT m.person_id, m.organization_id, m.id, m.name::text, m.address::text,
                o.title::text
            FROM memberships m
            JOIN people p ON p.id = m.person_id
            JOIN organizations o ON o.id = m.organization_id
            WHERE m.ended_at IS NULL AND p.disabled_at IS NULL AND EXISTS (
                SELECT FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                    AND r.key = 'owner')
            ORDER BY o.title, m.name, m.id",
        )
        .fetch_all(self.connection())
        .await?;
        let owner = |row: &sqlx::postgres::PgRow| {
            Ok(FoundOwner {
                person: PersonId::from_uuid(row.try_get("person_id")?),
                organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
                membership: MembershipId::from_uuid(row.try_get("id")?),
                shown: Owner {
                    name: row.try_get("name")?,
                    address: row.try_get("address")?,
                    organization: row.try_get("title")?,
                },
            })
        };
        rows.iter().map(owner).collect()
    }
}

impl Tx<InOrganization> {
    /// The roles inside Hallkeep, which every organization has. Gives the owner's.
    async fn create_roles(&mut self) -> Result<RoleId> {
        let owner = RoleId::new();
        for (role, title) in [
            (Role::Owner, "Owner"),
            (Role::Admin, "Admin"),
            (Role::Helper, "Helper"),
            (Role::Auditor, "Auditor"),
            (Role::Member, "Member"),
        ] {
            sqlx::query(
                "INSERT INTO roles (id, organization_id, key, title) VALUES ($1, $2, $3, $4)",
            )
            .bind(
                if role == Role::Owner {
                    owner
                } else {
                    RoleId::new()
                }
                .as_uuid(),
            )
            .bind(self.organization())
            .bind(role.as_str())
            .bind(title)
            .execute(self.connection())
            .await?;
        }
        Ok(owner)
    }

    /// Nobody is here yet who could give a role, so this one is not judged like the others. It is
    /// only for the transaction that makes the installation, which a setup link from the machine
    /// itself has allowed. So the log names the operator.
    async fn make_first_owner(&mut self, to: Named<MembershipId>, owner: RoleId) -> Result<()> {
        sqlx::query(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ($1, $2, $3)",
        )
        .bind(self.organization())
        .bind(to.id.as_uuid())
        .bind(owner.as_uuid())
        .execute(self.connection())
        .await?;
        let role = Role::Owner;
        self.record(Actor::Operator, &Event::RoleGiven { to, role })
            .await
    }
}

impl Tx<Joining> {
    /// Makes the person and their membership. Their address is only what they typed, so it is not
    /// verified: a mistake in it would otherwise let a stranger recover the owner.
    async fn join_as_new_person(
        &mut self,
        new: &NewInstallation,
        now: OffsetDateTime,
    ) -> Result<MembershipId> {
        let (organization, person) = self.both();
        sqlx::query("INSERT INTO people (id, name, created_at) VALUES ($1, $2, $3)")
            .bind(person)
            .bind(&new.name)
            .bind(now)
            .execute(self.connection())
            .await?;
        sqlx::query("INSERT INTO person_emails (id, person_id, address) VALUES ($1, $2, $3)")
            .bind(Uuid::now_v7())
            .bind(person)
            .bind(&new.address)
            .execute(self.connection())
            .await?;
        let membership = MembershipId::new();
        sqlx::query(
            "INSERT INTO memberships (id, organization_id, person_id, name, address)
            VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(membership.as_uuid())
        .bind(organization)
        .bind(person)
        .bind(&new.name)
        .bind(&new.address)
        .execute(self.connection())
        .await?;
        Ok(membership)
    }
}

impl Tx<AsPerson> {
    async fn add_passkey(
        &mut self,
        domain: &str,
        passkey: &NewPasskey,
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO passkeys
                (id, person_id, passkey_domain, credential_id, credential, name, created_at)
            VALUES ($1, $2, $3, $4, $5::jsonb, $6, $7)",
        )
        .bind(Uuid::now_v7())
        .bind(self.person())
        .bind(domain)
        .bind(&passkey.credential_id)
        .bind(&passkey.credential)
        .bind(&passkey.name)
        .bind(now)
        .execute(self.connection())
        .await?;
        self.record(None, None, &Event::PasskeyAdded).await
    }

    /// The person's name, if they are an owner now and not disabled.
    async fn name_of_owner(&mut self) -> Result<Option<String>> {
        let name = sqlx::query_scalar(
            "SELECT p.name::text FROM people p
            WHERE p.id = $1 AND p.disabled_at IS NULL AND EXISTS (
                SELECT FROM memberships m
                JOIN membership_roles h
                    ON h.organization_id = m.organization_id AND h.membership_id = m.id
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE m.person_id = p.id AND m.ended_at IS NULL AND r.app_id IS NULL
                    AND r.key = 'owner')",
        )
        .bind(self.person())
        .fetch_optional(self.connection())
        .await?;
        Ok(name)
    }

    /// Uses a link up, and with it every other one of the person's. Of two used at once, the second
    /// waits for the first and then finds none left to use.
    async fn use_recovery_link(&mut self, link: &[u8; 32], now: OffsetDateTime) -> Result<bool> {
        let used = sqlx::query(
            "UPDATE recovery_links SET used_at = $3
            WHERE person_id = $1 AND used_at IS NULL AND EXISTS (
                SELECT FROM recovery_links
                WHERE person_id = $1 AND token_hash = $2 AND used_at IS NULL AND expires_at > $3)",
        )
        .bind(self.person())
        .bind(link.as_slice())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(used.rows_affected() > 0)
    }

    async fn home(&mut self, session: &Session) -> Result<Home> {
        let name = sqlx::query_scalar("SELECT name::text FROM people WHERE id = $1")
            .bind(self.person())
            .fetch_one(self.connection())
            .await?;
        let rows: Vec<(Uuid, String, Vec<String>)> = sqlx::query_as(
            "SELECT o.id, o.title::text, ARRAY(
                SELECT r.key::text FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                    AND r.app_id IS NULL)
            FROM memberships m JOIN organizations o ON o.id = m.organization_id
            WHERE m.person_id = $1 AND m.ended_at IS NULL ORDER BY o.title, o.id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let (mut places, mut shown) = (Vec::new(), Vec::new());
        for (id, organization, held) in rows {
            if !session.tells_of(OrganizationId::from_uuid(id)) {
                continue;
            }
            shown.push(id);
            let held: Vec<Role> = held
                .iter()
                .map(|name| role(name))
                .collect::<Result<_, _>>()?;
            places.push(HomePlace {
                organization,
                role: held.into_iter().max().unwrap_or(Role::Member),
            });
        }
        let apps = sqlx::query_scalar(
            "SELECT a.title::text FROM apps a
            WHERE a.disabled_at IS NULL AND EXISTS (
                SELECT FROM memberships m JOIN access x ON x.organization_id = m.organization_id
                WHERE m.person_id = $1 AND m.ended_at IS NULL AND x.app_id = a.id
                    AND m.organization_id = ANY($2)
                    AND (x.membership_id = m.id OR x.group_id IN (
                        SELECT i.group_id FROM group_members i
                        WHERE i.organization_id = m.organization_id AND i.membership_id = m.id)))
            ORDER BY lower(a.title), a.id",
        )
        .bind(self.person())
        .bind(&shown)
        .fetch_all(self.connection())
        .await?;
        Ok(Home { name, places, apps })
    }
}

/// The name an organization has in files and commands: what is left of its title.
fn short_name(title: &str) -> String {
    let mut name = String::new();
    for letter in title.to_ascii_lowercase().chars() {
        if letter.is_ascii_alphanumeric() {
            name.push(letter);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    name.truncate(63);
    let name = name.trim_end_matches('-');
    if name.is_empty() {
        "organization".to_owned()
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Decision, Place, ProofRow, Proven, Reason, SessionId, Sessions, SignedInBy, decide_access,
        decide_fully_signed_in,
    };
    use tokio::task::JoinSet;

    use super::*;
    use crate::Error;
    use crate::testing::{Fixture, Member, TestDatabase};

    const LINK: [u8; 32] = [7; 32];
    const BROWSER: [u8; 32] = [8; 32];

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn passkey(id: u8) -> NewPasskey {
        NewPasskey {
            credential_id: vec![id; 16],
            credential: r#"{"counter": 1}"#.to_owned(),
            name: "Laptop".to_owned(),
        }
    }

    fn installation() -> NewInstallation {
        NewInstallation {
            issuer: "https://login.example.com".to_owned(),
            passkey_domain: "login.example.com".to_owned(),
            organization: "Northwind Dental & Co.".to_owned(),
            person: PersonId::new(),
            name: "Robin Vega".to_owned(),
            address: "robin@example.com".to_owned(),
            passkey: passkey(1),
        }
    }

    fn session(person: PersonId, by: SignedInBy) -> Session {
        Session {
            id: SessionId::new(),
            person,
            proofs: vec![ProofRow::new(Proven::SignIn(by), now())],
        }
    }

    async fn full(store: &Store, member: &Member) -> FullySignedIn {
        let decided = decide_fully_signed_in(store, member.person, member.session, now());
        decided.await.unwrap().unwrap()
    }

    async fn empty() -> (Store, TestDatabase) {
        let database = TestDatabase::create().await;
        (Store::open(&database.url()).await.unwrap(), database)
    }

    #[tokio::test]
    async fn setup_makes_an_organization_with_its_owner() {
        let (store, database) = empty().await;
        assert_eq!(store.installation().await, Ok(None));
        assert!(!store.setup_link_works(LINK, now()).await.unwrap());
        assert!(store.add_setup_link(LINK, now()).await.unwrap());
        assert!(store.setup_link_works(LINK, now()).await.unwrap());
        let new = installation();
        assert!(store.set_up(LINK, &new, now()).await.unwrap());

        let made = store.installation().await.unwrap().unwrap();
        assert_eq!(made.issuer, new.issuer);
        assert_eq!(made.passkey_domain, new.passkey_domain);
        assert_eq!(made.organization, Some(new.organization.clone()));
        let mine = session(new.person, SignedInBy::Passkey);
        let home = store.home(&mine).await.unwrap();
        let place = HomePlace {
            organization: new.organization.clone(),
            role: Role::Owner,
        };
        assert_eq!((home.name, home.places), (new.name, vec![place]));
        let found = store.passkey(new.person, &new.passkey_domain, &[1; 16]);
        assert_eq!(found.await.unwrap(), Some(new.passkey.credential));

        let name = "SELECT name FROM organizations";
        assert_eq!(database.value(name).await, "northwind-dental-co");
        let roles = "SELECT string_agg(key, ' ' ORDER BY key) FROM roles";
        assert_eq!(
            database.value(roles).await,
            "admin auditor helper member owner"
        );
        // Nobody has shown that the address is theirs.
        let verified = "SELECT count(*) || ' ' || count(verified_at) FROM person_emails";
        assert_eq!(database.value(verified).await, "1 0");
        let log = "SELECT string_agg(concat_ws(' ', organization_id IS NOT NULL, actor, kind), ', '
            ORDER BY id) FROM audit_log";
        assert_eq!(
            database.value(log).await,
            "t operator organization_made, f person passkey_added, t operator role_given"
        );
    }

    #[tokio::test]
    async fn a_setup_link_is_good_for_an_hour_and_until_setup_is_done() {
        let (store, database) = empty().await;
        let made = now();
        store.add_setup_link(LINK, made).await.unwrap();
        store.add_setup_link([6; 32], made).await.unwrap();
        let late = made + LINK_LASTS;
        assert!(!store.setup_link_works(LINK, late).await.unwrap());
        assert!(!store.setup_link_works([9; 32], made).await.unwrap());
        for (link, at) in [(LINK, late), ([9; 32], made)] {
            assert!(!store.set_up(link, &installation(), at).await.unwrap());
        }
        assert_eq!(store.installation().await, Ok(None));

        assert!(store.set_up(LINK, &installation(), made).await.unwrap());
        // Not the one that was used, nor one that was not.
        for link in [LINK, [6; 32]] {
            assert!(!store.setup_link_works(link, made).await.unwrap());
            assert!(!store.set_up(link, &installation(), made).await.unwrap());
        }
        assert!(!store.add_setup_link([5; 32], made).await.unwrap());
        let made = "SELECT (SELECT count(*) FROM organizations) || ' ' ||
            (SELECT count(*) FROM people) || ' ' || (SELECT count(*) FROM setup_links)";
        assert_eq!(database.value(made).await, "1 1 2");
    }

    /// With one link each, so that it is not the link that decides.
    #[tokio::test]
    async fn of_20_setups_at_once_one_wins() {
        let (store, database) = empty().await;
        let mut tries = JoinSet::new();
        for at in 0..20 {
            let store = store.clone();
            store.add_setup_link([at; 32], now()).await.unwrap();
            // Nothing of theirs is the same, so that only the order they are held to can stop them.
            let new = NewInstallation {
                issuer: format!("https://l{at}.example.com"),
                passkey_domain: format!("l{at}.example.com"),
                organization: format!("Organization {at}"),
                address: format!("robin{at}@example.com"),
                passkey: passkey(at),
                ..installation()
            };
            tries.spawn(async move { store.set_up([at; 32], &new, now()).await });
        }
        let won = tries.join_all().await;
        assert_eq!(won.iter().filter(|done| **done == Ok(true)).count(), 1);
        let made = "SELECT (SELECT count(*) FROM issuers) || ' ' || (SELECT count(*) FROM people)";
        assert_eq!(database.value(made).await, "1 1");
    }

    #[tokio::test]
    async fn a_setup_that_fails_makes_nothing_and_leaves_its_link() {
        let (store, database) = empty().await;
        store.add_setup_link(LINK, now()).await.unwrap();
        let bad = NewInstallation {
            address: "not an address".to_owned(),
            ..installation()
        };
        let failed = store.set_up(LINK, &bad, now()).await;
        assert!(matches!(failed, Err(Error::Invalid { .. })));
        assert_eq!(database.value("SELECT count(*) FROM issuers").await, "0");
        assert!(store.setup_link_works(LINK, now()).await.unwrap());
    }

    #[test]
    fn an_organizations_short_name_is_made_of_its_title() {
        let long = format!("{}-b", "a".repeat(62));
        for (title, name) in [
            ("Northwind Dental", "northwind-dental"),
            ("  A.B. & C!  ", "a-b-c"),
            ("東京", "organization"),
            (long.as_str(), long.trim_end_matches("-b")),
        ] {
            assert_eq!(short_name(title), name);
        }
        assert_eq!(short_name(&"a".repeat(200)).len(), 63);
    }

    /// Makes someone an owner behind the walls.
    async fn own(fixture: &Fixture, organization: OrganizationId, membership: MembershipId) {
        let sql = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, '{membership}', id FROM roles
            WHERE organization_id = '{organization}' AND key = 'owner'"
        );
        fixture.database.run(sql).await;
    }

    #[tokio::test]
    async fn an_owner_is_recovered_once_and_it_is_written_down() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let nobody = store.add_recovery_link(None, LINK, now()).await;
        assert_eq!(nobody, Ok(Recovery::Which(vec![])));
        own(&fixture, a.organization, a.shared.membership).await;
        own(&fixture, b.organization, b.shared.membership).await;

        let made = now();
        let recovery = store.add_recovery_link(None, LINK, made).await;
        let owner = Owner {
            name: "shared".to_owned(),
            address: "shared@example.com".to_owned(),
            organization: "Organization a".to_owned(),
        };
        assert_eq!(recovery, Ok(Recovery::Made(owner)));
        // Each organization they own is told, and of nothing but its own.
        let log =
            "SELECT string_agg(concat_ws(' ', o.name, l.actor, l.details -> 'owner' ->> 'id'),
            ', ' ORDER BY o.name) FROM audit_log l JOIN organizations o ON o.id = l.organization_id
            WHERE kind = 'recovery_link_made'";
        assert_eq!(
            fixture.database.value(log).await,
            format!(
                "org-a operator {}, org-b operator {}",
                a.shared.membership, b.shared.membership
            )
        );

        let person = fixture.shared;
        let found = Some((person, "shared".to_owned()));
        assert_eq!(store.recovering(LINK, made).await, Ok(found));
        let late = made + LINK_LASTS;
        assert_eq!(store.recovering(LINK, late).await, Ok(None));
        assert_eq!(store.recovering([9; 32], made).await, Ok(None));
        for (link, whose, at) in [
            (LINK, person, late),
            ([9; 32], person, made),
            (LINK, a.admin.person, made),
        ] {
            let done = store.recover(link, whose, &passkey(2), at).await;
            assert_eq!(done, Ok(false));
        }
        let mut tries = JoinSet::new();
        for at in 0..20 {
            let store = store.clone();
            tries.spawn(async move { store.recover(LINK, person, &passkey(at), made).await });
        }
        let won = tries.join_all().await;
        assert_eq!(won.iter().filter(|done| **done == Ok(true)).count(), 1);
        assert_eq!(store.recovering(LINK, made).await, Ok(None));
        let ids = store.passkey_ids(person, "login.example.com").await;
        assert_eq!(ids.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn using_a_recovery_link_ends_the_persons_others() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        own(&fixture, a.organization, a.shared.membership).await;
        own(&fixture, a.organization, a.member.membership).await;
        let elsewhere = [100; 32];
        for (address, link) in (0..20)
            .map(|at| ("shared@example.com", [at; 32]))
            .chain([("member@example.com", elsewhere)])
        {
            let made = store.add_recovery_link(Some(address), link, now()).await;
            assert!(matches!(made, Ok(Recovery::Made(_))), "{made:?}");
        }
        // One that does not work ends nothing.
        let late = now() + LINK_LASTS;
        for (link, at) in [([99; 32], now()), ([0; 32], late), (elsewhere, now())] {
            let done = store.recover(link, fixture.shared, &passkey(50), at).await;
            assert_eq!(done, Ok(false));
        }
        let works = async |link| store.recovering(link, now()).await.unwrap().is_some();
        assert!(works([0; 32]).await && works([1; 32]).await);

        let mut tries = JoinSet::new();
        for at in 0..20 {
            let (store, person) = (store.clone(), fixture.shared);
            tries.spawn(async move { store.recover([at; 32], person, &passkey(at), now()).await });
        }
        let won = tries.join_all().await;
        assert_eq!(won.iter().filter(|done| **done == Ok(true)).count(), 1);
        assert_eq!(won.iter().filter(|done| **done == Ok(false)).count(), 19);
        for at in 0..20 {
            assert!(!works([at; 32]).await);
        }
        assert!(works(elsewhere).await);
    }

    #[tokio::test]
    async fn a_recovery_link_is_worth_nothing_to_someone_who_is_no_owner_any_more() {
        let own_membership = |fixture: &Fixture| fixture.a.member.membership;
        for change in [
            "UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            "DELETE FROM membership_roles WHERE membership_id = '{}'",
            "UPDATE people SET disabled_at = now()
            WHERE id = (SELECT person_id FROM memberships WHERE id = '{}')",
        ] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            own(&fixture, a.organization, own_membership(&fixture)).await;
            store.add_recovery_link(None, LINK, now()).await.unwrap();
            assert!(store.recovering(LINK, now()).await.unwrap().is_some());
            let id = own_membership(&fixture).to_string();
            fixture.database.run(change.replace("{}", &id)).await;
            assert_eq!(store.recovering(LINK, now()).await, Ok(None), "{change}");
            let key = passkey(2);
            let done = store.recover(LINK, a.member.person, &key, now()).await;
            assert_eq!(done, Ok(false), "{change}");
            let none = store.add_recovery_link(None, [6; 32], now()).await;
            assert_eq!(none, Ok(Recovery::Which(vec![])), "{change}");
        }
    }

    #[tokio::test]
    async fn of_several_owners_the_operator_says_which() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        own(&fixture, a.organization, a.shared.membership).await;
        own(&fixture, a.organization, a.member.membership).await;
        for address in [None, Some("admin@example.com")] {
            let Recovery::Which(owners) =
                store.add_recovery_link(address, LINK, now()).await.unwrap()
            else {
                panic!("{address:?} was enough");
            };
            let names: Vec<_> = owners.iter().map(|owner| owner.name.as_str()).collect();
            assert_eq!(names, ["member", "shared"]);
        }
        assert_eq!(store.recovering(LINK, now()).await, Ok(None));
        let made = store
            .add_recovery_link(Some("Member@Example.com"), LINK, now())
            .await;
        assert!(matches!(made, Ok(Recovery::Made(owner)) if owner.name == "member"));
        let (person, _) = store.recovering(LINK, now()).await.unwrap().unwrap();
        assert_eq!(person, a.member.person);
    }

    #[tokio::test]
    async fn a_passkey_is_found_only_as_its_persons_and_for_its_domain() {
        let fixture = Fixture::create().await;
        let (store, me, other) = (
            &fixture.store,
            fixture.a.member.person,
            fixture.a.admin.person,
        );
        let domain = "login.example.com";
        let by = full(store, &fixture.a.member).await;
        let added = store.add_passkey(&by, domain, &passkey(1), now()).await;
        assert_eq!(added, Ok(true));
        let find = async |person, domain, id: u8| {
            let found = store.passkey(person, domain, &[id; 16]).await;
            found.unwrap().is_some()
        };
        assert!(find(me, domain, 1).await);
        assert!(!find(other, domain, 1).await);
        assert!(!find(PersonId::new(), domain, 1).await);
        assert!(!find(me, "other.example.com", 1).await);
        assert!(!find(me, domain, 2).await);
        assert_eq!(store.passkey_ids(me, "other.example.com").await, Ok(vec![]));
        let by = full(store, &fixture.a.admin).await;
        let again = store.add_passkey(&by, domain, &passkey(1), now()).await;
        assert_eq!(again.unwrap_err().code(), "passkey_taken");
    }

    #[tokio::test]
    async fn a_passkeys_counter_moves_on_once_for_each_use() {
        let fixture = Fixture::create().await;
        let (store, me) = (&fixture.store, fixture.a.member.person);
        let by = full(store, &fixture.a.member).await;
        let domain = "login.example.com";
        let added = store.add_passkey(&by, domain, &passkey(1), now()).await;
        assert_eq!(added, Ok(true));
        let (one, two) = (r#"{"counter": 1}"#, r#"{"counter": 2}"#);
        let used = async |person, was, becomes| {
            let used = store.passkey_used(person, &[1; 16], was, becomes, now());
            used.await.unwrap()
        };
        assert!(!used(fixture.a.admin.person, one, two).await);
        assert!(used(me, one, two).await);
        assert!(!used(me, one, two).await);
        assert!(used(me, two, two).await);
        let noted = "SELECT count(*) FROM passkeys WHERE last_used_at IS NOT NULL";
        assert_eq!(fixture.database.value(noted).await, "1");
    }

    #[tokio::test]
    async fn a_step_is_taken_once_in_time_and_by_its_own_browser() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let began = now();
        let id = store
            .keep_step(BROWSER, r#"{"a": 1}"#, began)
            .await
            .unwrap();
        for (id, browser, at) in [
            (id, [9; 32], began),
            (id, BROWSER, began + STEP_LASTS),
            (StepId::new(), BROWSER, began),
        ] {
            assert_eq!(store.take_step(id, browser, at).await, Ok(None));
        }
        let mut tries = JoinSet::new();
        for _ in 0..50 {
            let store = store.clone();
            tries.spawn(async move { store.take_step(id, BROWSER, began).await.unwrap() });
        }
        let taken: Vec<_> = tries.join_all().await.into_iter().flatten().collect();
        assert_eq!(taken, [r#"{"a": 1}"#]);
    }

    #[tokio::test]
    async fn a_request_is_kept_for_its_own_browser() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let app = Mention {
            id: fixture.a.app,
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let request = |app| PendingRequest {
            app,
            continue_at: "/oauth/continue".to_owned(),
            data: r#"{"nonce": "n"}"#.to_owned(),
        };
        let began = now();
        for request in [request(Some(app)), request(None)] {
            let id = store
                .keep_request(BROWSER, &[], &request, began)
                .await
                .unwrap();
            let late = began + REQUEST_LASTS;
            assert_eq!(store.request(id, [9; 32], began).await, Ok(None));
            assert_eq!(store.request(id, BROWSER, late).await, Ok(None));
            let found = store.request(id, BROWSER, began).await;
            assert_eq!(found, Ok(Some(request)));
        }
        for elsewhere in [
            "https://elsewhere.example.com",
            "//elsewhere.example.com",
            "/\\elsewhere.example.com",
            "/a?b=c",
            "/a\n",
            "",
        ] {
            let request = PendingRequest {
                continue_at: elsewhere.to_owned(),
                ..request(None)
            };
            let kept = store.keep_request(BROWSER, &[], &request, began).await;
            assert!(matches!(kept, Err(Error::Invalid { .. })), "{elsewhere:?}");
        }
    }

    /// Anyone can have requests kept, without signing in.
    #[tokio::test]
    async fn requests_that_wait_are_bounded_for_a_browser_and_for_all() {
        const OTHER: [u8; 32] = [2; 32];
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let database = &fixture.database;
        database.run("DELETE FROM pending_requests").await;
        let request = PendingRequest {
            app: None,
            continue_at: "/oauth/continue".to_owned(),
            data: "{}".to_owned(),
        };
        let keep = |browser, also| store.keep_request(browser, also, &request, now());
        let others = keep([3; 32], &[]).await.unwrap();
        // The cookies of one browser, turn by turn: it is their requests together that count.
        let mut kept = Vec::new();
        for turn in 0..=REQUESTS_OF_A_BROWSER {
            let (browser, also) = if turn % 2 == 0 {
                (BROWSER, &[OTHER])
            } else {
                (OTHER, &[BROWSER])
            };
            kept.push((browser, keep(browser, also).await.unwrap()));
        }
        for (turn, (browser, id)) in kept.into_iter().enumerate() {
            let found = store.request(id, browser, now()).await.unwrap();
            assert_eq!(found.is_some(), turn > 0, "{turn}");
        }
        let found = store.request(others, [3; 32], now()).await.unwrap();
        assert!(found.is_some());

        let count = "SELECT count(*) FROM pending_requests";
        let waiting = REQUESTS_OF_A_BROWSER + 1;
        assert_eq!(database.value(count).await, waiting.to_string());
        let room = usize::try_from(REQUESTS_IN_ALL).unwrap() - waiting;
        database
            .run(format!(
                "INSERT INTO pending_requests (id, browser_hash, continue_at, data, expires_at)
                SELECT gen_random_uuid(), sha256(n::text::bytea), '/a', '{{}}', now() + interval '1 hour'
                FROM generate_series(2, {room}) AS n"
            ))
            .await;
        // The last that there is room for, and one more.
        assert!(keep([4; 32], &[]).await.is_ok());
        assert_eq!(keep([5; 32], &[]).await, Err(Error::TooManyWaiting));
        assert_eq!(database.value(count).await, REQUESTS_IN_ALL.to_string());
        // Someone with a request of their own gives up the oldest of it only for a new one.
        assert_eq!(keep(BROWSER, &[OTHER]).await.map(|_| ()), Ok(()));
        assert_eq!(database.value(count).await, REQUESTS_IN_ALL.to_string());
    }

    #[tokio::test]
    async fn what_has_expired_is_removed_and_nothing_else() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        assert_eq!(store.remove_expired().await, Ok(0));
        fixture
            .database
            .run(
                "UPDATE setup_links SET expires_at = now(); UPDATE recovery_links SET
                expires_at = now(); UPDATE passkey_steps SET expires_at = now();
                UPDATE pending_requests SET expires_at = now()",
            )
            .await;
        store.keep_step(BROWSER, "{}", now()).await.unwrap();
        let people = fixture.database.value("SELECT count(*) FROM people").await;
        let removed = store.remove_expired().await.unwrap();
        assert_eq!(removed, 3 + people.parse::<u64>().unwrap());
        let steps = "SELECT count(*) FROM passkey_steps";
        assert_eq!(fixture.database.value(steps).await, "1");
    }

    /// The list says what the decision would.
    #[tokio::test]
    async fn the_apps_on_a_persons_page_are_those_that_open() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let name = |app: AppId, title: &str| {
            format!("UPDATE apps SET title = '{title}' WHERE id = '{app}'")
        };
        for sql in [name(a.app, "zeta"), name(b.app, "Alpha")] {
            fixture.database.run(sql).await;
        }
        let own = |person| session(person, SignedInBy::Passkey);
        let everyone = [
            &a.admin, &a.member, &a.ended, &a.shared, &b.member, &b.ended,
        ];
        let same = async || {
            let mut lists = Vec::new();
            for (at, member) in (0..).zip(everyone) {
                let person = member.person;
                let start = store.start_session(person, SignedInBy::Passkey, [at; 32], now());
                let session = start.await.unwrap().unwrap();
                let mut opens = Vec::new();
                for (app, title) in [(b.app, "Alpha"), (a.app, "zeta")] {
                    let decision = decide_access(store, person, app, None, session, now());
                    if let Decision::Granted(_) = decision.await.unwrap() {
                        opens.push(title);
                    }
                }
                let home = store.home(&own(person)).await.unwrap();
                assert_eq!(home.apps, opens);
                lists.push(opens.len());
            }
            fixture
                .database
                .run("UPDATE sessions SET cookie_hash = sha256(id::text::bytea)")
                .await;
            lists
        };
        assert_eq!(same().await, [1, 1, 0, 2, 1, 0]);
        let off = format!("UPDATE apps SET disabled_at = now() WHERE id = '{}'", a.app);
        fixture.database.run(off).await;
        assert_eq!(same().await, [0, 0, 0, 1, 1, 0]);
        fixture
            .database
            .run("DELETE FROM access WHERE group_id IS NOT NULL")
            .await;
        assert_eq!(same().await, [0, 0, 0, 0, 0, 0]);

        let home = store.home(&own(fixture.shared)).await.unwrap();
        let places = ["Organization a", "Organization b"].map(|organization| HomePlace {
            organization: organization.to_owned(),
            role: Role::Member,
        });
        assert_eq!(home.places, places);
        let home = store.home(&own(a.ended.person)).await.unwrap();
        assert_eq!(home.places, []);
        // With more than one organization there is no single title to show.
        let installation = store.installation().await.unwrap().unwrap();
        assert_eq!(installation.organization, None);
    }

    /// Whoever runs one organization's login could be the one who looks.
    #[tokio::test]
    async fn an_outside_login_shows_nothing_of_other_organizations() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let title = format!("UPDATE apps SET title = 'B''s' WHERE id = '{}'", b.app);
        fixture.database.run(title).await;
        for (by, places, apps) in [
            (SignedInBy::Passkey, 2, 2),
            (SignedInBy::OutsideLogin(a.organization), 1, 1),
            (SignedInBy::OutsideLogin(OrganizationId::new()), 0, 0),
        ] {
            let home = store.home(&session(fixture.shared, by)).await.unwrap();
            assert_eq!((home.places.len(), home.apps.len()), (places, apps));
            if let SignedInBy::OutsideLogin(_) = by {
                let elsewhere = |place: &HomePlace| place.organization == "Organization b";
                assert!(!home.places.iter().any(elsewhere));
                assert!(!home.apps.contains(&"B's".to_owned()));
            }
        }
    }

    #[tokio::test]
    async fn nobody_adds_a_passkey_whose_sign_in_ended_meanwhile() {
        for change in [
            "UPDATE sessions SET revoked_at = now() WHERE id = '{session}'",
            "UPDATE people SET disabled_at = now() WHERE id = '{person}'",
        ] {
            let fixture = Fixture::create().await;
            let (store, me) = (&fixture.store, &fixture.a.member);
            let by = full(store, me).await;
            let change = change
                .replace("{session}", &me.session.as_uuid().to_string())
                .replace("{person}", &me.person.as_uuid().to_string());
            fixture.database.run(&change).await;
            let domain = "login.example.com";
            let added = store.add_passkey(&by, domain, &passkey(1), now()).await;
            assert_eq!(added, Ok(false), "{change}");
            let have = store.passkey_ids(me.person, domain).await.unwrap();
            assert!(!have.contains(&passkey(1).credential_id), "{change}");
        }
    }

    #[tokio::test]
    async fn a_refusal_is_found_by_its_reference() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = a.member.person;
        let app = Mention {
            id: a.app,
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let place = Place {
            organization: a.organization,
            membership: a.member.membership,
        };
        let refused = |places| Refused {
            reason: Reason::NoAccess,
            places,
        };
        let unknown = SignInRefusal::PasskeyUnknown;
        store.sign_in_refused(None, unknown, "R1").await.unwrap();
        let failed = SignInRefusal::PasskeyFailed;
        store.sign_in_refused(Some(me), failed, "R2").await.unwrap();
        let there = refused(vec![place]);
        store.app_refused(me, &app, &there, "R3").await.unwrap();
        let nowhere = refused(vec![]);
        store.app_refused(me, &app, &nowhere, "R4").await.unwrap();
        let log = "SELECT string_agg(concat_ws(' ', reference, actor, kind, details ->> 'why',
                organization_id IS NOT NULL, person_id IS NOT NULL), ', ' ORDER BY reference)
            FROM audit_log WHERE reference IS NOT NULL";
        assert_eq!(
            fixture.database.value(log).await,
            "R1 person sign_in_refused passkey_unknown f f, \
            R2 person sign_in_refused passkey_failed f t, \
            R3 person app_refused t t, R4 person app_refused f t"
        );
        store.answers().await.unwrap();
    }
}
