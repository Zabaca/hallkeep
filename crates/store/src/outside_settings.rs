//! An organization's outside logins as rows, and the tries of them (ticket 44, part 1). What a login proves of
//! people is in [`crate::sessions`], and who comes in by one in [`crate::outside_people`]. Nothing here leads there.

use std::collections::BTreeSet;

use hallkeep_core::{
    Acting, Actor, AgentId, AppId, BEGUN_LASTS, BegunTry, Event, Failure, InUse, KeyId, LastTry,
    LetsIn, MOST_OUTSIDE_LOGINS, Made, Maker, MemberAccount, MembershipId, Mention, Named,
    NewOutsideLogin, NotAllowed, Once, OnlyIf, OutsideKind, OutsideLoginChange,
    OutsideLoginFailure, OutsideLoginId, OutsideLoginNoted, OutsideLoginSettings,
    OutsideLoginToTry, OutsideLogins, Permission, Role, SamlHistory, SealedOutsideSecret,
    SignedTry, TakenBecause, TheirCertificate, TheirSaml, TheirSamlChange, TurnOnOutside,
    WAITING_OF_A_PERSON, WhoCameBy, WhoSet, takes_a_certificate, takes_a_known_key,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::{Called, name_in};
use crate::error::{Error, Result};
use crate::leave_dates::set_by;
use crate::organization::expected;
use crate::scope::{InOrganization, System, Tx};
use crate::tokens::Ended;
use crate::tries;

/// To set one up, to try it and to be shown its secret's place, which is not to be shown the secret.
const NEEDS: Permission = Permission::ChangeOrganization;

impl From<OutsideLoginFailure> for Error {
    fn from(why: OutsideLoginFailure) -> Self {
        Failure::OutsideLogin(why).into()
    }
}

impl OutsideLogins for Store {
    async fn outside_logins(&self, by: &Acting) -> Result<Vec<OutsideLoginSettings>> {
        self.read(by, |mut tx| async move {
            let logins = tx.every_outside_login().await?;
            Ok((tx, logins))
        })
        .await
    }

    async fn known_keys(&self, by: &Acting, keys: Vec<[u8; 32]>) -> Result<Vec<[u8; 32]>> {
        let keys = &keys;
        self.read(by, |mut tx| async move {
            let known = tx.known_keys(keys).await?;
            Ok((tx, known))
        })
        .await
    }

    async fn add_outside_login(
        &self,
        by: &Acting,
        new: &NewOutsideLogin,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<OutsideLoginSettings>> {
        self.change(by, NEEDS, |mut tx, _| async move {
            if let Some(id) = tx.once(by, once, new.id.as_uuid(), now).await? {
                let made = tx.outside_login(OutsideLoginId::from_uuid(id)).await;
                let gone = Error::from(OutsideLoginFailure::NotThere);
                return match made {
                    Err(why) if why == gone => Err(Failure::OnceGone.into()),
                    made => Ok((tx, Made::Before(made?))),
                };
            }
            tx.add_outside_login(by, new, now).await?;
            let login = tx.outside_login(new.id).await?;
            Ok((tx, Made::Now(login)))
        })
        .await
    }

    async fn change_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: Option<i64>,
        change: &OutsideLoginChange,
    ) -> Result<OutsideLoginSettings> {
        // What somebody else may sign with goes before every change that waits.
        if change.saml.taken_because.is_some() {
            return self
                .take_away(by, NEEDS, |mut tx, own| async move {
                    tx.change_outside_login(by, own.role(), login, version, change)
                        .await?;
                    let is = tx.outside_login(login).await?;
                    // The login has another edition then, against which what it proved is held.
                    Ok((tx, is, Ended::by_the_database()))
                })
                .await;
        }
        self.change(by, NEEDS, |mut tx, own| async move {
            tx.change_outside_login(by, own.role(), login, version, change)
                .await?;
            let is = tx.outside_login(login).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn remove_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: Option<i64>,
    ) -> Result<()> {
        self.take_away(by, NEEDS, |mut tx, _| async move {
            tx.remove_outside_login(by, login, version).await?;
            // It is off, so nobody comes in by it.
            Ok((tx, (), Ended::no_access()))
        })
        .await
    }

    async fn outside_accounts_of(
        &self,
        by: &Acting,
        member: MembershipId,
    ) -> Result<Vec<MemberAccount>> {
        self.accounts_of(by, member).await
    }

    async fn remove_outside_account(
        &self,
        by: &Acting,
        member: MembershipId,
        account: Uuid,
        now: OffsetDateTime,
    ) -> Result<MemberAccount> {
        self.remove_account(by, member, account, now).await
    }

    async fn turn_on_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        read: &TurnOnOutside,
    ) -> Result<OutsideLoginSettings> {
        self.turn_on(by, login, read).await
    }

    async fn turn_off_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        end: &[AgentId],
        now: OffsetDateTime,
    ) -> Result<OutsideLoginSettings> {
        self.turn_off(by, login, end, now).await
    }

    async fn who_set_up_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
    ) -> Result<(Option<Maker>, Option<Maker>)> {
        self.who_set_up(by, login).await
    }

    async fn who_came_by(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> Result<WhoCameBy> {
        self.let_in(by, login, now).await
    }

    async fn outside_login_to_try(
        &self,
        by: &Acting,
        login: OutsideLoginId,
    ) -> Result<OutsideLoginToTry> {
        if !by.may(NEEDS) {
            return Err(NotAllowed::Permission.into());
        }
        self.read(by, |mut tx| async move {
            let login = tx.outside_login_to_try(login).await?;
            Ok((tx, login))
        })
        .await
    }

    async fn begin_outside_try(&self, begun: &BegunTry, now: OffsetDateTime) -> Result<()> {
        self.begin_try("try", begun, now).await
    }

    async fn outside_login_tried(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: i64,
        what: Option<SignedTry>,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.change(by, NEEDS, |mut tx, _| async move {
            let (member, _) = who(by.actor());
            let title: Option<Called> = sqlx::query_scalar(
                "UPDATE outside_logins SET tried_at = $4, tried_by = $5, tried_with = $6, tried_name_is_address = $7
                WHERE organization_id = $1 AND id = $2 AND version = $3 RETURNING title::text",
            )
            .bind(tx.organization())
            .bind(login.as_uuid())
            .bind(version)
            .bind(now)
            .bind(member)
            .bind(what.map(|what| what.with.to_vec()))
            .bind(what.map(|what| what.name_is_address))
            .fetch_optional(tx.connection())
            .await?;
            let Some(Called(name)) = title else {
                return Ok((tx, false));
            };
            let login = Named { id: login, name };
            tx.record(by.actor(), &Event::OutsideLoginTried { login })
                .await?;
            Ok((tx, true))
        })
        .await
    }
}

impl Store {
    /// `what` says how the other server speaks.
    pub(crate) async fn begin_try(
        &self,
        what: &'static str,
        begun: &BegunTry,
        now: OffsetDateTime,
    ) -> Result<()> {
        let share = &tries::person(begun.person);
        self.system(System::SignIn, |mut tx| async move {
            tx.make_room("outside_begun", share, WAITING_OF_A_PERSON, now)
                .await?;
            let mut tx = tx.in_organization(begun.organization).await?;
            sqlx::query(
                "INSERT INTO outside_begun (id, state_hash, what, organization_id, login_id, version,
                    person_id, sealed, share, expires_at)
                VALUES ($1, $2, $10, $3, $4, $5, $6, $7, $8, $9)",
            )
            .bind(begun.id)
            .bind(begun.state.as_slice())
            .bind(begun.organization.as_uuid())
            .bind(begun.login.as_uuid())
            .bind(begun.version)
            .bind(begun.person.as_uuid())
            .bind(&begun.sealed)
            .bind(share.as_slice())
            .bind(now + BEGUN_LASTS)
            .bind(what)
            .execute(tx.connection())
            .await?;
            Ok((tx.enter(System::SignIn).await?, ()))
        })
        .await
    }
}

macro_rules! select {
    ($rest:literal) => {
        concat!(
            "SELECT l.id, l.kind, l.issuer, l.client_id, l.only_claim, l.only_is, l.lets_in,
                l.sign_in, l.sign_in_set_at, l.address_in, l.name_in,
                l.title::text, l.disabled_at IS NULL AS is_on, l.tried_at, l.version, l.created_at,
                (SELECT coalesce(jsonb_agg(jsonb_build_object('id', a.id, 'name', a.name, 'title', a.title)
                    ORDER BY a.id), '[]') FROM customer_logins c JOIN apps a ON a.id = c.app_id
                    WHERE c.login_id = l.id) AS customers_of,
                EXISTS (SELECT FROM outside_secrets s
                    WHERE s.organization_id = l.organization_id AND s.login_id = l.id) AS has_secret
            FROM outside_logins l WHERE l.organization_id = $1 ",
            $rest
        )
    };
}

pub(crate) fn named(login: &OutsideLoginSettings) -> Named<OutsideLoginId> {
    Named {
        id: login.id,
        name: login.title.clone(),
    }
}

/// Whoever did it, for the two columns that say so. At the machine itself it is neither.
fn who(by: Actor) -> (Option<Uuid>, Option<Uuid>) {
    match by {
        Actor::Person(member) => (Some(member.as_uuid()), None),
        Actor::Agent(agent) => (None, Some(agent.as_uuid())),
        Actor::Operator | Actor::System => (None, None),
    }
}

/// A member by the two columns that name one, or None where there is none.
fn member(row: &PgRow, id: &str, name: &str) -> Result<Option<Named<MembershipId>>> {
    let Some(id) = row.try_get::<Option<Uuid>, _>(id)? else {
        return Ok(None);
    };
    Ok(Some(Named {
        id: MembershipId::from_uuid(id),
        name: name_in(row, name)?,
    }))
}

/// Whoever set something, by the columns that say so of a certificate and of the address.
fn who_set(row: &PgRow) -> Result<WhoSet> {
    let name: Option<Called> = row.try_get("set_by_name")?;
    Ok(WhoSet {
        by: set_by(
            row.try_get("set_by_membership")?,
            row.try_get("set_by_agent")?,
            name.map(|Called(name)| name),
        ),
        on_word_of: member(row, "on_word_of", "on_word_of_name")?,
    })
}

/// Another login that leads to the same server is nothing that a program can know beforehand.
fn same_server(why: sqlx::Error) -> Error {
    let is_there = why.as_database_error().and_then(|why| why.constraint())
        == Some("outside_logins_saml_issuer");
    if is_there {
        OutsideLoginFailure::SameServer.into()
    } else {
        why.into()
    }
}

fn unknown() -> Error {
    Error::Refused {
        state: "decode".to_owned(),
    }
}

/// Which server it is, by the two columns that say so.
pub(crate) fn kind(row: &PgRow) -> Result<OutsideKind> {
    Ok(match (row.try_get("kind")?, row.try_get("issuer")?) {
        ("open_id", Some(issuer)) => OutsideKind::OpenId { issuer },
        ("google", None) => OutsideKind::Google,
        ("github", None) => OutsideKind::GitHub,
        ("saml", issuer) => OutsideKind::Saml(TheirSaml {
            issuer,
            sign_in: row.try_get("sign_in")?,
            sign_in_set_at: row.try_get("sign_in_set_at")?,
            certificates: Vec::new(),
            address_in: row.try_get("address_in")?,
            name_in: row.try_get("name_in")?,
            history: Box::default(),
        }),
        _ => return Err(unknown()),
    })
}

fn settings(row: &PgRow) -> Result<OutsideLoginSettings> {
    let kind = kind(row)?;
    let (claim, is): (Option<String>, Option<String>) =
        (row.try_get("only_claim")?, row.try_get("only_is")?);
    let Called(title) = row.try_get("title")?;
    let Json(mut customers_of): Json<Vec<Mention<AppId>>> = row.try_get("customers_of")?;
    for app in &mut customers_of {
        Called(app.title) = std::mem::take(&mut app.title).into();
    }
    Ok(OutsideLoginSettings {
        id: OutsideLoginId::from_uuid(row.try_get::<Uuid, _>("id")?),
        kind,
        title,
        client_id: row.try_get("client_id")?,
        has_secret: row.try_get("has_secret")?,
        only: claim.zip(is).map(|(claim, is)| OnlyIf { claim, is }),
        lets_in: LetsIn::from_name(row.try_get("lets_in")?).ok_or_else(unknown)?,
        on: row.try_get("is_on")?,
        customers_of,
        tried_at: row.try_get("tried_at")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
    })
}

/// The server of this one of them, where it speaks SAML.
fn server_of(logins: &mut [OutsideLoginSettings], of: Uuid) -> Option<&mut TheirSaml> {
    let login = logins.iter_mut().find(|login| login.id.as_uuid() == of)?;
    match &mut login.kind {
        OutsideKind::Saml(server) => Some(server),
        _ => None,
    }
}

/// Without who added it and tried it, and so without whether that shows that it is the server's.
fn certificate(row: &PgRow) -> Result<TheirCertificate> {
    Ok(TheirCertificate {
        der: row.try_get("certificate")?,
        fingerprint: row.try_get("fingerprint")?,
        key: row.try_get("key_hash")?,
        ends_at: row.try_get("ends_at")?,
        added_at: row.try_get("added_at")?,
        added_by: None,
        last_signed_at: row.try_get("last_signed_at")?,
        last_tried_by: None,
        signs_people_in: false,
        key_may_be_known: false,
    })
}

impl Tx<InOrganization> {
    /// All of them, the oldest first.
    pub(crate) async fn every_outside_login(&mut self) -> Result<Vec<OutsideLoginSettings>> {
        let rows = sqlx::query(select!("ORDER BY l.id"))
            .bind(self.organization())
            .fetch_all(self.connection())
            .await?;
        let mut logins = rows.iter().map(settings).collect::<Result<Vec<_>>>()?;
        self.add_certificates(&mut logins).await?;
        Ok(logins)
    }

    /// The same as a file has them: of nobody it says who set or tried what, and nobody is read for it.
    pub(crate) async fn outside_logins_of_a_file(&mut self) -> Result<Vec<OutsideLoginSettings>> {
        let rows = sqlx::query(select!("ORDER BY l.id"))
            .bind(self.organization())
            .fetch_all(self.connection())
            .await?;
        let mut logins = rows.iter().map(settings).collect::<Result<Vec<_>>>()?;
        let rows = sqlx::query(
            "SELECT login_id, certificate, fingerprint::bytea, key_hash::bytea, ends_at, added_at, last_signed_at
            FROM outside_certificates WHERE organization_id = $1 ORDER BY added_at, fingerprint",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        for row in rows {
            if let Some(server) = server_of(&mut logins, row.try_get("login_id")?) {
                server.certificates.push(certificate(&row)?);
            }
        }
        Ok(logins)
    }

    /// It is off, whoever adds it.
    pub(crate) async fn add_outside_login(
        &mut self,
        by: &Acting,
        new: &NewOutsideLogin,
        now: OffsetDateTime,
    ) -> Result<()> {
        let there: i64 =
            sqlx::query_scalar("SELECT count(*) FROM outside_logins WHERE organization_id = $1")
                .bind(self.organization())
                .fetch_one(self.connection())
                .await?;
        if there >= i64::from(MOST_OUTSIDE_LOGINS) {
            return Err(OutsideLoginFailure::TooMany.into());
        }
        let mut login = OutsideLoginSettings::new(new.id, new.kind.clone(), now);
        login.apply(&new.set)?;
        self.takes_no_known_key(&login).await?;
        let ((member, agent), word) = (who(by.actor()), self.on_word_of(by.actor()).await?);
        sqlx::query(
            "INSERT INTO outside_logins
                (id, organization_id, disabled_at, created_at, kind, issuer, title,
                set_up_at, set_up_by_membership, set_up_by_agent, set_up_on_word_of)
            VALUES ($1, $2, $3, $3, $4, $5, $6, clock_timestamp(), $7, $8, $9)",
        )
        .bind(login.id.as_uuid())
        .bind(self.organization())
        .bind(now)
        .bind(login.kind.as_str())
        .bind(login.kind.issuer())
        .bind(&login.title)
        .bind(member)
        .bind(agent)
        .bind(word)
        .execute(self.connection())
        .await
        .map_err(same_server)?;
        self.save_outside_login(by.actor(), &login, &new.set)
            .await?;
        let event = Event::OutsideLoginAdded {
            login: named(&login),
            set_up: (&login).into(),
        };
        self.record(by.actor(), &event).await?;
        Ok(())
    }

    /// The same by a file. **It says nothing of whom a login by SAML believes while people come in by it, or could since
    /// they are connected:** an owner does that who has read what is there, and says why a certificate goes. The rest
    /// is changed as by hand, on the list that is there.
    pub(crate) async fn change_outside_login_by_file(
        &mut self,
        by: &Acting,
        role: Role,
        login: OutsideLoginId,
        change: &OutsideLoginChange,
    ) -> Result<()> {
        sqlx::query("SELECT FROM outside_logins WHERE organization_id = $1 AND id = $2 FOR UPDATE")
            .bind(self.organization())
            .bind(login.as_uuid())
            .execute(self.connection())
            .await?;
        self.may_be_changed_by_file(login, change).await?;
        let version = self.outside_login(login).await?.version;
        self.change_outside_login(by, role, login, Some(version), change)
            .await
    }

    /// Refuses what a file may not change of a login. It changes nothing.
    pub(crate) async fn may_be_changed_by_file(
        &mut self,
        login: OutsideLoginId,
        change: &OutsideLoginChange,
    ) -> Result<()> {
        let is = self.outside_login(login).await?;
        let is_another = is
            .kind
            .saml()
            .is_some_and(|server| server.believes_another(&change.saml).is_some());
        if is_another && (is.on || self.is_somebody_connected(login).await?) {
            return Err(OutsideLoginFailure::NotByFile.into());
        }
        Ok(())
    }

    pub(crate) async fn change_outside_login(
        &mut self,
        by: &Acting,
        role: Role,
        login: OutsideLoginId,
        version: Option<i64>,
        change: &OutsideLoginChange,
    ) -> Result<()> {
        // Whoever turns it on at this moment turns it on as it is before this or after it, and knows which.
        sqlx::query("SELECT FROM outside_logins WHERE organization_id = $1 AND id = $2 FOR UPDATE")
            .bind(self.organization())
            .bind(login.as_uuid())
            .execute(self.connection())
            .await?;
        let mut is = self.outside_login(login).await?;
        expected(version, is.version)?;
        if let (Some(server), Some(all)) = (is.kind.saml(), &change.saml.certificates)
            && server.lacks(all)
        {
            return Err(Failure::VersionOld(is.version).into());
        }
        // The list that is sent takes the place of the one that is there, and somebody else may have added to that.
        if is.on && version.is_none() && change.saml.certificates.is_some() {
            return Err(OutsideLoginFailure::VersionWanted.into());
        }
        let was = named(&is);
        let had = is.kind.saml().map(|server| server.certificates.clone());
        // One that is on is in use whoever is connected.
        let is_connected = change.saml != TheirSamlChange::default()
            && !is.on
            && self.is_somebody_connected(login).await?;
        let changes = is.apply_in_use(change, is_connected)?;
        self.takes_no_known_key(&is).await?;
        let set_up = OutsideLoginNoted::after(&is, &changes, is_connected);
        if InUse::of(&changes, &set_up).is_some_and(InUse::takes_an_owner) {
            self.takes_an_owner(by, role)?;
        }
        if changes.is_empty() {
            return Ok(());
        }
        if is.on
            && takes_a_certificate(&changes)
            && !self
                .goes_on_signing(&is, had.as_deref(), change.saml.taken_because)
                .await?
        {
            self.leaves_an_owner(by, &[login], OffsetDateTime::now_utc())
                .await?;
        }
        self.save_outside_login(by.actor(), &is, change).await?;
        if takes_a_known_key(&changes) {
            self.keep_known_keys(&is, had.as_deref()).await?;
            if is.on {
                self.new_edition(login).await?;
            }
        }
        let event = Event::OutsideLoginChanged {
            login: was,
            changes,
            set_up,
        };
        self.record(by.actor(), &event).await?;
        Ok(())
    }

    /// Only one that is off.
    pub(crate) async fn remove_outside_login(
        &mut self,
        by: &Acting,
        login: OutsideLoginId,
        version: Option<i64>,
    ) -> Result<()> {
        let was = self.outside_login(login).await?;
        expected(version, was.version)?;
        if was.on {
            return Err(OutsideLoginFailure::IsOn.into());
        }
        // What people of customers connected goes with it for good, of whom nothing is known here.
        if !was.customers_of.is_empty() {
            return Err(OutsideLoginFailure::IsOpen.into());
        }
        // What is connected by it stays written down without its login, so that whoever was ended is known
        // again. What it let in cannot be found by it any more: whoever says yes to an agent reads of it.
        let let_in = if self.is_of_an_agent() {
            Some(
                self.who_came_by(login, OffsetDateTime::now_utc())
                    .await?
                    .counts,
            )
        } else {
            None
        };
        sqlx::query("DELETE FROM outside_logins WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(login.as_uuid())
            .execute(self.connection())
            .await?;
        let event = Event::OutsideLoginRemoved {
            login: named(&was),
            set_up: (&was).into(),
            let_in,
        };
        self.record(by.actor(), &event).await?;
        Ok(())
    }

    /// Refuses a certificate that is new here when somebody said before that others may have its key. The server goes on
    /// naming it until somebody changes that there, so it comes back with the next reading of its metadata.
    async fn takes_no_known_key(&mut self, is: &OutsideLoginSettings) -> Result<()> {
        let all = is
            .kind
            .saml()
            .map_or(&[][..], |server| &server.certificates);
        let new: Vec<_> = all.iter().filter(|one| one.added_at.is_none()).collect();
        if new.is_empty() {
            return Ok(());
        }
        let keys: Vec<_> = new.iter().map(|one| one.key).collect();
        let known = self.known_keys(&keys).await?;
        match new.iter().find(|one| known.contains(&one.key)) {
            Some(back) => Err(OutsideLoginFailure::KeyComesBack(back.fingerprint).into()),
            None => Ok(()),
        }
    }

    async fn known_keys(&mut self, keys: &[[u8; 32]]) -> Result<Vec<[u8; 32]>> {
        let known = sqlx::query_scalar(
            "SELECT key_hash::bytea FROM outside_known_keys
                WHERE organization_id = $1 AND key_hash::bytea = ANY ($2)",
        )
        .bind(self.organization())
        .bind(keys.iter().map(|one| one.to_vec()).collect::<Vec<_>>())
        .fetch_all(self.connection())
        .await?;
        Ok(known)
    }

    /// Writes down the keys of those that went, each once.
    async fn keep_known_keys(
        &mut self,
        is: &OutsideLoginSettings,
        had: Option<&[TheirCertificate]>,
    ) -> Result<()> {
        let stay = is
            .kind
            .saml()
            .map_or(&[][..], |server| &server.certificates);
        let gone = had.unwrap_or_default().iter();
        let gone = gone.filter(|one| !stay.iter().any(|stays| stays.key == one.key));
        let keys: BTreeSet<_> = gone.map(|one| one.key.to_vec()).collect();
        sqlx::query(
            "INSERT INTO outside_known_keys (organization_id, key_hash)
            SELECT $1, key FROM unnest($2::bytea[]) key ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(Vec::from_iter(keys))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whether a certificate that stays, or another one with its key, is known to be the server's.
    /// When the server has another one now, it has to have signed after each one that goes, or that is not so. When
    /// somebody else may have the key, they could sign with it once more to keep it here, so then it is not asked.
    async fn goes_on_signing(
        &mut self,
        is: &OutsideLoginSettings,
        had: Option<&[TheirCertificate]>,
        because: Option<TakenBecause>,
    ) -> Result<bool> {
        let server = is.kind.saml();
        let stay = server.map_or(&[][..], |server| &server.certificates);
        let (stays, goes): (Vec<_>, Vec<_>) = had
            .unwrap_or_default()
            .iter()
            .partition(|one| stay.iter().any(|stays| stays.key == one.key));
        let last = goes.iter().filter_map(|one| one.last_signed_at).max();
        let last = last.filter(|_| because != Some(TakenBecause::KeyMayBeKnown));
        for one in stays {
            if one.last_signed_at > last && one.signs_people_in {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether somebody who is connected to this login is let in by it, as far as anybody can know here.
    pub(crate) async fn lets_them_in(&mut self, login: OutsideLoginId) -> Result<bool> {
        let is = self.outside_login(login).await?;
        let Some(server) = is.kind.saml() else {
            return Ok(true);
        };
        Ok(server.certificates.iter().any(|one| one.signs_people_in))
    }

    /// Whether this person is an owner here now, and not disabled.
    pub(crate) async fn is_owner(&mut self, member: MembershipId) -> Result<bool> {
        let Some(whom) = self.member(member).await? else {
            return Ok(false);
        };
        let owners = self.owners(None).await?;
        Ok(owners.contains(&whom.person))
    }

    /// Whether somebody comes in by it once it is on, or goes on who was let in by it.
    async fn is_somebody_connected(&mut self, login: OutsideLoginId) -> Result<bool> {
        let came = self.who_came_by(login, OffsetDateTime::now_utc()).await?;
        Ok(came.counts.people > 0 || came.counts.agents > 0)
    }

    /// Whoever came in by it does so again, as after a change of the login itself.
    async fn new_edition(&mut self, login: OutsideLoginId) -> Result<()> {
        for sql in [
            "DELETE FROM outside_editions WHERE organization_id = $1 AND login_id = $2",
            "INSERT INTO outside_editions (organization_id, login_id) VALUES ($1, $2)",
        ] {
            let done = sqlx::query(sql).bind(self.organization());
            let done = done.bind(login.as_uuid());
            done.execute(self.connection()).await?;
        }
        Ok(())
    }

    /// On whose word an agent does this: whoever said yes to it, or otherwise whoever its key goes back to. The log
    /// has the same, and lets it go one day.
    async fn on_word_of(&mut self, by: Actor) -> Result<Option<Uuid>> {
        match (by, self.watched.allowed_by()) {
            (Actor::Agent(_), Some(Actor::Person(member))) => Ok(Some(member.as_uuid())),
            (Actor::Agent(_), None) => {
                let word = sqlx::query_scalar(
                    "SELECT coalesce(made_by_membership, goes_back_to) FROM keys
                    WHERE organization_id = $1 AND id = $2",
                )
                .bind(self.organization())
                .bind(self.word.key.map(KeyId::as_uuid));
                Ok(word.fetch_optional(self.connection()).await?.flatten())
            }
            _ => Ok(None),
        }
    }

    pub(crate) async fn outside_login(
        &mut self,
        login: OutsideLoginId,
    ) -> Result<OutsideLoginSettings> {
        let row = sqlx::query(select!("AND l.id = $2"))
            .bind(self.organization())
            .bind(login.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        let mut found = [settings(&row.ok_or(OutsideLoginFailure::NotThere)?)?];
        self.add_certificates(&mut found).await?;
        let [login] = found;
        Ok(login)
    }

    /// The certificates of those that speak SAML, the oldest first.
    async fn add_certificates(&mut self, logins: &mut [OutsideLoginSettings]) -> Result<()> {
        let by_saml: Vec<_> = logins
            .iter()
            .filter(|login| login.kind.saml().is_some())
            .map(|login| login.id.as_uuid())
            .collect();
        if by_saml.is_empty() {
            return Ok(());
        }
        self.add_history(logins, &by_saml).await?;
        let rows = sqlx::query(
            "SELECT c.login_id, c.certificate, c.fingerprint::bytea, c.key_hash::bytea, c.ends_at, c.added_at,
                c.last_signed_at, c.last_tried_by, t.name::text AS tried_name,
                c.added_by_membership AS set_by_membership, c.added_by_agent AS set_by_agent,
                coalesce(m.name::text, a.name::text) AS set_by_name,
                c.added_on_word_of AS on_word_of, w.name::text AS on_word_of_name,
                k.key_hash IS NOT NULL AS key_may_be_known
            FROM outside_certificates c
            LEFT JOIN outside_known_keys k ON k.organization_id = c.organization_id AND k.key_hash = c.key_hash
            LEFT JOIN memberships t ON t.organization_id = c.organization_id AND t.id = c.last_tried_by
            LEFT JOIN memberships m ON m.organization_id = c.organization_id AND m.id = c.added_by_membership
            LEFT JOIN agents a ON a.organization_id = c.organization_id AND a.id = c.added_by_agent
            LEFT JOIN memberships w ON w.organization_id = c.organization_id AND w.id = c.added_on_word_of
            WHERE c.organization_id = $1 AND c.login_id = ANY ($2)
            ORDER BY c.added_at, c.fingerprint",
        )
        .bind(self.organization())
        .bind(by_saml)
        .fetch_all(self.connection())
        .await?;
        let mut owners = BTreeSet::new();
        for row in &rows {
            if let Some(by) = row.try_get("last_tried_by")?
                && self.is_owner(MembershipId::from_uuid(by)).await?
            {
                owners.insert(by);
            }
        }
        for row in rows {
            if let Some(server) = server_of(logins, row.try_get("login_id")?) {
                let one = certificate(&row)?;
                let tried_by: Option<Uuid> = row.try_get("last_tried_by")?;
                server.certificates.push(TheirCertificate {
                    added_by: Some(who_set(&row)?),
                    signs_people_in: one.last_signed_at.is_some()
                        && tried_by.is_none_or(|by| owners.contains(&by)),
                    last_tried_by: member(&row, "last_tried_by", "tried_name")?,
                    key_may_be_known: row.try_get("key_may_be_known")?,
                    ..one
                });
            }
        }
        let named = logins.iter().filter_map(|login| login.kind.saml());
        let named: BTreeSet<_> = named.flat_map(TheirSaml::names).collect();
        let known = self.people_known(&Vec::from_iter(named)).await?;
        for login in logins {
            if let OutsideKind::Saml(server) = &mut login.kind {
                let names: BTreeSet<_> = server.names().collect();
                let of_it = known.iter().filter(|one| names.contains(&one.id));
                server.history.people = of_it.cloned().collect();
            }
        }
        Ok(())
    }

    /// Who set the address of each, who tried it last, and when it was turned on.
    async fn add_history(
        &mut self,
        logins: &mut [OutsideLoginSettings],
        by_saml: &[Uuid],
    ) -> Result<()> {
        let rows = sqlx::query(
            "SELECT l.id, l.turned_on_at, l.sign_in_set_at, l.tried_with::bytea, l.tried_by,
                l.tried_name_is_address,
                t.name::text AS tried_name, l.sign_in_set_by_membership AS set_by_membership,
                l.sign_in_set_by_agent AS set_by_agent, coalesce(m.name::text, a.name::text) AS set_by_name,
                l.sign_in_set_on_word_of AS on_word_of, w.name::text AS on_word_of_name
            FROM outside_logins l
            LEFT JOIN memberships t ON t.organization_id = l.organization_id AND t.id = l.tried_by
            LEFT JOIN memberships m ON m.organization_id = l.organization_id AND m.id = l.sign_in_set_by_membership
            LEFT JOIN agents a ON a.organization_id = l.organization_id AND a.id = l.sign_in_set_by_agent
            LEFT JOIN memberships w ON w.organization_id = l.organization_id AND w.id = l.sign_in_set_on_word_of
            WHERE l.organization_id = $1 AND l.id = ANY ($2)",
        )
        .bind(self.organization())
        .bind(by_saml)
        .fetch_all(self.connection())
        .await?;
        for row in rows {
            let Some(server) = server_of(logins, row.try_get("id")?) else {
                continue;
            };
            let is_set = row.try_get::<Option<OffsetDateTime>, _>("sign_in_set_at")?;
            let with: Option<[u8; 32]> = row.try_get("tried_with")?;
            // Of a try from before that was written down nothing is known, so it has to be made again.
            let what = with.zip(row.try_get("tried_name_is_address")?);
            let what = what.map(|(with, name_is_address)| SignedTry {
                with,
                name_is_address,
            });
            let by = member(&row, "tried_by", "tried_name")?;
            *server.history = SamlHistory {
                sign_in_set_by: is_set.map(|_| who_set(&row)).transpose()?,
                last_try: what.map(|what| LastTry { by, what }),
                turned_on_at: row.try_get("turned_on_at")?,
                people: Vec::new(),
            };
        }
        Ok(())
    }

    /// Those that are there already stay as somebody added them.
    async fn save_certificates(
        &mut self,
        by: Actor,
        login: OutsideLoginId,
        all: &[TheirCertificate],
    ) -> Result<()> {
        let fingerprints: Vec<_> = all.iter().map(|one| one.fingerprint.to_vec()).collect();
        sqlx::query(
            "DELETE FROM outside_certificates
            WHERE organization_id = $1 AND login_id = $2 AND fingerprint::bytea <> ALL ($3)",
        )
        .bind(self.organization())
        .bind(login.as_uuid())
        .bind(fingerprints)
        .execute(self.connection())
        .await?;
        let ((member, agent), word) = (who(by), self.on_word_of(by).await?);
        for one in all.iter().filter(|one| one.added_at.is_none()) {
            sqlx::query(
                "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at,
                    added_by_membership, added_by_agent, added_on_word_of)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(self.organization())
            .bind(login.as_uuid())
            .bind(&one.der)
            .bind(one.key.as_slice())
            .bind(one.ends_at)
            .bind(member)
            .bind(agent)
            .bind(word)
            .execute(self.connection())
            .await?;
        }
        Ok(())
    }

    /// The same with its secret.
    pub(crate) async fn outside_login_to_try(
        &mut self,
        login: OutsideLoginId,
    ) -> Result<OutsideLoginToTry> {
        let settings = self.outside_login(login).await?;
        let secret: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT sealed FROM outside_secrets WHERE organization_id = $1 AND login_id = $2",
        )
        .bind(self.organization())
        .bind(login.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let secret = secret.map(SealedOutsideSecret);
        Ok(OutsideLoginToTry { settings, secret })
    }

    /// Whether it was tried is not written here: the database takes that away with whatever counts.
    async fn save_outside_login(
        &mut self,
        by: Actor,
        login: &OutsideLoginSettings,
        change: &OutsideLoginChange,
    ) -> Result<()> {
        let only = login.only.as_ref();
        let saml = login.kind.saml();
        let ((member, agent), word) = (who(by), self.on_word_of(by).await?);
        sqlx::query(
            "UPDATE outside_logins SET title = $3, client_id = $4, only_claim = $5, only_is = $6,
                lets_in = $7, issuer = $8, sign_in = $9, address_in = $10, name_in = $11,
                sign_in_set_by_membership =
                    CASE WHEN sign_in IS DISTINCT FROM $9 THEN $12 ELSE sign_in_set_by_membership END,
                sign_in_set_by_agent = CASE WHEN sign_in IS DISTINCT FROM $9 THEN $13 ELSE sign_in_set_by_agent END,
                sign_in_set_on_word_of =
                    CASE WHEN sign_in IS DISTINCT FROM $9 THEN $14 ELSE sign_in_set_on_word_of END,
                client_set_at = CASE WHEN client_id IS DISTINCT FROM $4 THEN clock_timestamp() ELSE client_set_at END,
                client_set_by_membership =
                    CASE WHEN client_id IS DISTINCT FROM $4 THEN $12 ELSE client_set_by_membership END,
                client_set_by_agent = CASE WHEN client_id IS DISTINCT FROM $4 THEN $13 ELSE client_set_by_agent END,
                client_set_on_word_of =
                    CASE WHEN client_id IS DISTINCT FROM $4 THEN $14 ELSE client_set_on_word_of END,
                version = version + 1
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(login.id.as_uuid())
        .bind(&login.title)
        .bind(&login.client_id)
        .bind(only.map(|only| &only.claim))
        .bind(only.map(|only| &only.is))
        .bind(login.lets_in.as_str())
        .bind(login.kind.issuer())
        .bind(saml.and_then(|server| server.sign_in.as_ref()))
        .bind(saml.and_then(|server| server.address_in.as_ref()))
        .bind(saml.and_then(|server| server.name_in.as_ref()))
        .bind(member)
        .bind(agent)
        .bind(word)
        .execute(self.connection())
        .await
        .map_err(same_server)?;
        if let Some(server) = saml.filter(|_| change.saml.certificates.is_some()) {
            self.save_certificates(by, login.id, &server.certificates)
                .await?;
        }
        let Some(SealedOutsideSecret(sealed)) = &change.secret else {
            return Ok(());
        };
        sqlx::query(
            "INSERT INTO outside_secrets (organization_id, login_id, sealed) VALUES ($1, $2, $3)
            ON CONFLICT (organization_id, login_id) DO UPDATE SET sealed = excluded.sealed",
        )
        .bind(self.organization())
        .bind(login.id.as_uuid())
        .bind(sealed)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, now) = (walk.store, walk.by, OffsetDateTime::now_utc());
    let new = tests::google();
    let done = store.add_outside_login(by, &new, None, now).await;
    walk.did("add_outside_login", done).await;
    let change = OutsideLoginChange {
        title: Some("Work account".to_owned()),
        ..OutsideLoginChange::default()
    };
    let done = store.change_outside_login(by, new.id, None, &change).await;
    walk.did("change_outside_login", done).await;
    // Also there when none could be made.
    let saml = OutsideLoginId::new();
    let there = format!(
        "INSERT INTO outside_logins (id, organization_id, kind, title, issuer, sign_in, disabled_at)
            VALUES ('{saml}', '{0}', 'saml', 'Northwind', 'urn:{saml}', 'https://sso.example.com/in', now());
        INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at)
            VALUES ('{0}', '{saml}', 'one', sha256('one'::bytea), now())",
        walk.side.organization
    );
    walk.prepare(there).await;
    let change = OutsideLoginChange {
        saml: TheirSamlChange {
            certificates: Some(Vec::new()),
            taken_because: Some(TakenBecause::KeyMayBeKnown),
            ..TheirSamlChange::default()
        },
        ..OutsideLoginChange::default()
    };
    let done = store.change_outside_login(by, saml, None, &change).await;
    walk.did("change_outside_login takes_a_certificate", done)
        .await;
    let is = store.outside_logins(by).await;
    let version = is
        .ok()
        .and_then(|is| Some(is.iter().find(|one| one.id == new.id)?.version));
    let version = version.unwrap_or_default();
    let done = store
        .outside_login_tried(by, new.id, version, None, now)
        .await;
    walk.did("outside_login_tried", done).await;
    // One that is there also when none could be made.
    let there = walk.side.outside.id;
    let done = store.turn_off_outside_login(by, there, &[], now).await;
    walk.did("turn_off", done).await;
    // It takes an owner, and what they turn on was tried.
    let ready = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{0}', '{1}', '{2}')
            ON CONFLICT DO NOTHING;
        UPDATE organizations SET rules = '{{\"methods\": [\"passkey\"], \"second_step\": false}}' WHERE id = '{0}';
        UPDATE outside_logins SET client_id = 'hallkeep' WHERE id = '{there}';
        INSERT INTO outside_secrets (organization_id, login_id, sealed) VALUES ('{0}', '{there}', 'sealed')
            ON CONFLICT DO NOTHING;
        UPDATE outside_logins SET tried_at = now() WHERE id = '{there}'",
        walk.side.organization, walk.side.admin.membership, walk.side.roles.owner
    );
    walk.prepare(ready).await;
    let is = format!("SELECT version::text FROM outside_logins WHERE id = '{there}'");
    let is = walk.fixture.database.value(is).await.parse().unwrap();
    let done = store
        .turn_on_outside_login(by, there, &TurnOnOutside::at(is))
        .await;
    walk.did("turn_on", done).await;
    let off = "UPDATE outside_logins SET disabled_at = now()";
    walk.prepare(off.to_owned()).await;
    walk.fixture
        .database
        .run("DELETE FROM outside_people; DELETE FROM customer_logins")
        .await;
    let (member, id) = (walk.side.member.membership, Uuid::now_v7());
    let account = format!(
        "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
        VALUES ('{id}', '{}', '{}', '{there}', 'https://accounts.google.com', '{id}', now())",
        walk.side.organization,
        walk.side.member.person.as_uuid()
    );
    walk.fixture.database.run(account).await;
    let done = store.remove_outside_account(by, member, id, now).await;
    walk.did("remove_account", done).await;
    let done = store.remove_outside_login(by, there, None).await;
    walk.did("remove_outside_login", done).await;
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::digest::{SHA256, digest};
    use sqlx::{AssertSqlSafe, Executor};
    use time::Duration;
    use time::macros::datetime;

    use hallkeep_core::{BegunOutside, MembershipId, OutsidePeople, TheirSamlChange};

    use super::*;
    use crate::manage::tests::inside;
    use crate::testing::{Fixture, Side};

    pub(super) fn google() -> NewOutsideLogin {
        NewOutsideLogin {
            id: OutsideLoginId::new(),
            kind: OutsideKind::Google,
            set: OutsideLoginChange {
                client_id: Some("hallkeep".to_owned()),
                secret: Some(SealedOutsideSecret(b"sealed".to_vec())),
                ..OutsideLoginChange::default()
            },
        }
    }

    fn begun(side: &Side, login: OutsideLoginId, version: i64, state: u8) -> BegunTry {
        BegunTry {
            id: Uuid::now_v7(),
            state: [state; 32],
            organization: side.organization,
            login,
            version,
            person: side.admin.person,
            sealed: b"sealed".to_vec(),
        }
    }

    fn failed<T>(why: OutsideLoginFailure) -> Result<T> {
        Err(why.into())
    }

    /// A new login is off, and turning one on is nothing that a change can say.
    #[tokio::test]
    async fn a_login_is_made_turned_off_and_stays_so() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let new = google();
        let made = store.add_outside_login(&by, &new, None, now).await;
        let made = made.unwrap().into_inner();
        assert!(made.has_secret && made.tried_at.is_none());
        let state = format!(
            "SELECT concat(disabled_at IS NOT NULL, ' ',
                (SELECT count(*) FROM outside_editions WHERE login_id = l.id))
            FROM outside_logins l WHERE id = '{}'",
            new.id
        );
        assert_eq!(fixture.database.value(state.clone()).await, "t 0");
        let change = OutsideLoginChange {
            title: Some("Work account".to_owned()),
            client_id: Some("another".to_owned()),
            secret: Some(SealedOutsideSecret(b"new".to_vec())),
            only: Some(Some(OnlyIf {
                claim: "hd".to_owned(),
                is: "northwind.example".to_owned(),
            })),
            lets_in: Some(LetsIn::Everybody),
            ..OutsideLoginChange::default()
        };
        let changed = store
            .change_outside_login(&by, new.id, Some(made.version), &change)
            .await
            .unwrap();
        assert_eq!(changed.version, made.version + 1);
        assert_eq!(changed.lets_in, LetsIn::Everybody);
        assert!(
            store
                .outside_login_tried(&by, new.id, changed.version, None, now)
                .await
                .unwrap()
        );
        assert_eq!(fixture.database.value(state).await, "t 0");
        let old = store
            .change_outside_login(&by, new.id, Some(made.version), &change)
            .await;
        assert_eq!(old, Err(Failure::VersionOld(changed.version).into()));
    }

    pub(super) fn certificate(of: u8) -> TheirCertificate {
        TheirCertificate {
            der: vec![of],
            fingerprint: digest(&SHA256, &[of]).as_ref().try_into().unwrap(),
            key: [of; 32],
            ends_at: datetime!(2031-02-09 12:00 UTC),
            added_at: None,
            last_signed_at: None,
            last_tried_by: None,
            signs_people_in: false,
            key_may_be_known: false,
            added_by: None,
        }
    }

    fn by_saml(saml: TheirSamlChange) -> OutsideLoginChange {
        OutsideLoginChange {
            saml,
            ..OutsideLoginChange::default()
        }
    }

    fn sso() -> TheirSamlChange {
        TheirSamlChange {
            issuer: Some("https://sso.northwind.example".to_owned()),
            sign_in: Some("https://sso.northwind.example/in".to_owned()),
            certificates: Some(vec![certificate(1), certificate(2)]),
            address_in: Some(Some("mail".to_owned())),
            ..TheirSamlChange::default()
        }
    }

    fn new_by_saml() -> NewOutsideLogin {
        NewOutsideLogin {
            id: OutsideLoginId::new(),
            kind: OutsideKind::Saml(TheirSaml::default()),
            set: by_saml(TheirSamlChange::default()),
        }
    }

    /// Our side is needed first, so there is nothing of theirs in the beginning.
    #[tokio::test]
    async fn a_login_by_saml_is_filled_in_later_and_says_who_set_what() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let [admin, other] = [&fixture.a.admin, &fixture.a.member];
        let an_admin_too = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
            fixture.a.organization, other.membership, fixture.a.roles.admin
        );
        fixture.database.run(an_admin_too).await;
        let by = inside(store, &fixture.a, admin).await;
        let new = new_by_saml();
        let made = store.add_outside_login(&by, &new, None, now).await;
        let made = made.unwrap().into_inner();
        assert_eq!(made.kind, OutsideKind::Saml(TheirSaml::default()));
        let change = async |by: &Acting, saml| {
            store
                .change_outside_login(by, new.id, None, &by_saml(saml))
                .await
        };
        let set = change(&by, sso()).await.unwrap();
        let server = set.kind.saml().unwrap().clone();
        assert_eq!(server.sign_in, sso().sign_in);
        assert_eq!(server.address_in.as_deref(), Some("mail"));
        let ders = |server: &TheirSaml| {
            let mut ders: Vec<_> = server.certificates.iter().map(|one| one.der[0]).collect();
            ders.sort_unstable();
            ders
        };
        assert_eq!(ders(&server), [1, 2]);

        // Somebody else changes one thing of each, and the rest goes on being by whoever set it.
        let by_other = inside(store, &fixture.a, other).await;
        let one_more = TheirSamlChange {
            certificates: Some(vec![certificate(1), certificate(3)]),
            ..TheirSamlChange::default()
        };
        let set = change(&by_other, one_more).await.unwrap();
        assert_eq!(ders(set.kind.saml().unwrap()), [1, 3]);
        let who = |id: MembershipId| id.as_uuid().to_string();
        let of_login = format!("FROM outside_logins WHERE id = '{}'", new.id);
        let set_by = format!("SELECT sign_in_set_by_membership {of_login}");
        assert_eq!(fixture.database.value(&set_by).await, who(admin.membership));
        let added = |der: u8| {
            let sql = format!(
                "SELECT added_by_membership FROM outside_certificates
                WHERE login_id = '{}' AND certificate = '\\x0{der}'",
                new.id
            );
            fixture.database.value(sql)
        };
        assert_eq!(added(1).await, who(admin.membership));
        assert_eq!(added(3).await, who(other.membership));
        let moved = TheirSamlChange {
            sign_in: Some("https://sso.northwind.example/other".to_owned()),
            ..TheirSamlChange::default()
        };
        change(&by_other, moved).await.unwrap();
        assert_eq!(fixture.database.value(&set_by).await, who(other.membership));

        // The list has the certificates of each login with it.
        let all = store.outside_logins(&by).await.unwrap();
        let here = all.iter().find(|login| login.id == new.id).unwrap();
        assert_eq!(ders(here.kind.saml().unwrap()), [1, 3]);
        let other = all.iter().find(|login| login.title == "Northwind").unwrap();
        assert_eq!(other.kind.saml().unwrap().certificates.len(), 1);
    }

    /// Refusal R68: whoever names a certificate as one that is there read that before somebody else took it away.
    #[tokio::test]
    async fn a_certificate_that_was_taken_away_meanwhile_does_not_come_back() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let new = NewOutsideLogin {
            set: by_saml(sso()),
            ..new_by_saml()
        };
        let made = store.add_outside_login(&by, &new, None, OffsetDateTime::now_utc());
        let made = made.await.unwrap().into_inner();
        let there = made.kind.saml().unwrap().certificates.clone();
        let change = async |all: Vec<TheirCertificate>| {
            let saml = by_saml(TheirSamlChange {
                certificates: Some(all),
                ..TheirSamlChange::default()
            });
            store.change_outside_login(&by, new.id, None, &saml).await
        };
        let taken = change(vec![there[0].clone()]).await.unwrap();
        let both = change(vec![there[1].clone(), certificate(3)]).await;
        assert_eq!(both, Err(Failure::VersionOld(taken.version).into()));
        // The certificate itself, given anew, is somebody's word for it.
        let anew = TheirCertificate {
            added_at: None,
            ..there[1].clone()
        };
        let is = change(vec![there[0].clone(), anew]).await.unwrap();
        assert_eq!(is.kind.saml().unwrap().certificates.len(), 2);
    }

    /// Refusal R68: with two logins to one server, whoever sets up one could hold a name in it that is somebody
    /// else's in the other.
    #[tokio::test]
    async fn a_second_login_to_a_server_by_saml_is_refused() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let first = NewOutsideLogin {
            set: by_saml(sso()),
            ..new_by_saml()
        };
        store
            .add_outside_login(&by, &first, None, now)
            .await
            .unwrap();
        let same = OutsideLoginFailure::SameServer;
        let second = NewOutsideLogin {
            id: OutsideLoginId::new(),
            ..first.clone()
        };
        let added = store.add_outside_login(&by, &second, None, now).await;
        assert_eq!(added, failed(same));
        let empty = new_by_saml();
        store
            .add_outside_login(&by, &empty, None, now)
            .await
            .unwrap();
        let set = store.change_outside_login(&by, empty.id, None, &first.set);
        assert_eq!(set.await, failed(same));
        // Another organization has nothing to do with it, and hears nothing of it.
        let elsewhere = inside(store, &fixture.b, &fixture.b.admin).await;
        let added = store.add_outside_login(&elsewhere, &second, None, now);
        assert!(added.await.is_ok());
    }

    /// An admin adds a certificate while somebody turns the login on: one of the two is refused, whichever is first,
    /// so that nobody turns on what they did not see.
    #[tokio::test]
    async fn a_certificate_is_not_added_while_the_login_is_turned_on() {
        let fixture = Fixture::create().await;
        let (store, database) = (&fixture.store, &fixture.database);
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let all = store.outside_logins(&by).await.unwrap();
        let login = all.into_iter().find(|login| login.kind.saml().is_some());
        let login = login.unwrap();
        let adds = by_saml(TheirSamlChange {
            certificates: Some(vec![certificate(1)]),
            ..TheirSamlChange::default()
        });
        let add = || store.change_outside_login(&by, login.id, None, &adds);
        let turn_on = format!(
            "UPDATE outside_logins SET disabled_at = NULL WHERE id = '{}' AND version = {}",
            login.id, login.version
        );
        let mut one = database.superuser().await;
        let mut other = database.superuser().await;

        // The adding is first. It holds the login while it waits to write the certificate, and what was shown before
        // it is turned on no more.
        one.execute("BEGIN; LOCK TABLE outside_certificates IN SHARE MODE")
            .await
            .unwrap();
        let turns_on = async {
            database.until_one_waits().await;
            let turned = other.execute(AssertSqlSafe(turn_on.clone()));
            let lets_go = async {
                database.until_waiting(2, || false).await;
                one.execute("COMMIT").await.unwrap();
            };
            tokio::join!(turned, lets_go).0
        };
        let (added, turned) = tokio::join!(add(), turns_on);
        let was = added.unwrap();
        assert!(!was.on && was.version > login.version);
        assert_eq!(turned.unwrap().rows_affected(), 0);

        // The switch is first.
        let turn_on = turn_on.replace(
            &format!("version = {}", login.version),
            &format!("version = {}", was.version),
        );
        let turns_on = format!("BEGIN; {turn_on}");
        one.execute(AssertSqlSafe(turns_on)).await.unwrap();
        let two = by_saml(TheirSamlChange {
            certificates: Some(vec![certificate(1), certificate(2)]),
            ..TheirSamlChange::default()
        });
        let commits = async {
            database.until_one_waits().await;
            one.execute("COMMIT").await.unwrap();
        };
        let adds = store.change_outside_login(&by, login.id, Some(was.version), &two);
        let (added, ()) = tokio::join!(adds, commits);
        assert_eq!(added, failed(OutsideLoginFailure::ByOwner));
        let is = store.outside_logins(&by).await.unwrap();
        let is = is.iter().find(|one| one.id == login.id).unwrap();
        assert!(is.on);
        assert_eq!(is.kind.saml().unwrap().certificates.len(), 1);
    }

    /// Refusal R60: the word that a login was tried is good for the login as it was tried, and goes with whatever is
    /// changed of it, by whichever way.
    #[tokio::test]
    async fn a_login_that_was_changed_was_not_tried() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let new = google();
        let id = new.id;
        let made = store.add_outside_login(&by, &new, None, now).await;
        made.unwrap();
        let only = Some(OnlyIf {
            claim: "hd".to_owned(),
            is: "northwind.example".to_owned(),
        });
        let none = OutsideLoginChange::default;
        for (change, still) in [
            (
                OutsideLoginChange {
                    title: Some("Work".to_owned()),
                    ..none()
                },
                true,
            ),
            (
                OutsideLoginChange {
                    client_id: Some("b".to_owned()),
                    ..none()
                },
                false,
            ),
            (
                OutsideLoginChange {
                    secret: Some(SealedOutsideSecret(b"new".to_vec())),
                    ..none()
                },
                false,
            ),
            (
                OutsideLoginChange {
                    only: Some(only),
                    ..none()
                },
                false,
            ),
            (
                OutsideLoginChange {
                    lets_in: Some(LetsIn::Everybody),
                    ..none()
                },
                false,
            ),
        ] {
            let version = store
                .outside_logins(&by)
                .await
                .unwrap()
                .pop()
                .unwrap()
                .version;
            assert!(
                store
                    .outside_login_tried(&by, id, version, None, now)
                    .await
                    .unwrap()
            );
            let is = store
                .change_outside_login(&by, id, None, &change)
                .await
                .unwrap();
            assert_eq!(is.tried_at.is_some(), still, "{change:?}");
            // Whoever set off before the change and comes back after it tried another login.
            let late = store.outside_login_tried(&by, id, version, None, now).await;
            assert_eq!(late, Ok(false), "{change:?}");
        }
        // The switch by which part 2 turns it on leaves the word standing.
        let version = store
            .outside_logins(&by)
            .await
            .unwrap()
            .pop()
            .unwrap()
            .version;
        store
            .outside_login_tried(&by, id, version, None, now)
            .await
            .unwrap();
        let switch = format!("UPDATE outside_logins SET disabled_at = NULL WHERE id = '{id}'");
        fixture.database.run(switch).await;
        let tried = format!("SELECT tried_at IS NOT NULL FROM outside_logins WHERE id = '{id}'");
        assert_eq!(fixture.database.value(tried).await, "true");
    }

    /// Refusal R60: fifty who come back with one state at once are one, and after ten minutes nobody is.
    #[tokio::test]
    async fn what_was_begun_counts_once_and_for_ten_minutes() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let (a, by) = (
            &fixture.a,
            inside(&fixture.store, &fixture.a, &fixture.a.admin).await,
        );
        let login = store.add_outside_login(&by, &google(), None, now).await;
        let login = login.unwrap().into_inner();
        let one = begun(a, login.id, login.version, 7);
        store.begin_outside_try(&one, now).await.unwrap();
        assert_eq!(store.take_outside_begun([8; 32], now).await, Ok(None));
        let mut all = tokio::task::JoinSet::new();
        for _ in 0..50 {
            let store = store.clone();
            all.spawn(async move { store.take_outside_begun([7; 32], now).await });
        }
        let came: Vec<_> = all
            .join_all()
            .await
            .into_iter()
            .filter_map(Result::unwrap)
            .collect();
        assert_eq!(came, [BegunOutside::Try(one)]);

        let late = begun(a, login.id, login.version, 9);
        store.begin_outside_try(&late, now).await.unwrap();
        let over = store.take_outside_begun([9; 32], now + BEGUN_LASTS).await;
        assert_eq!(over, Ok(None));
        let just = now + BEGUN_LASTS - Duration::seconds(1);
        assert_eq!(
            store.take_outside_begun([9; 32], just).await,
            Ok(Some(BegunOutside::Try(late)))
        );

        // With the login goes whoever is on the way.
        let gone = begun(a, login.id, login.version, 10);
        store.begin_outside_try(&gone, now).await.unwrap();
        store
            .remove_outside_login(&by, login.id, None)
            .await
            .unwrap();
        assert_eq!(store.take_outside_begun([10; 32], now).await, Ok(None));
    }

    /// Refusal R60: whoever is not an admin of this very organization sets up nothing, tries nothing and is not
    /// told that there is a login.
    #[tokio::test]
    async fn only_an_admin_of_its_own_organization_has_anything_of_a_login() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let new = google();
        let made = store.add_outside_login(&by, &new, None, now).await;
        made.unwrap();

        let elsewhere = inside(store, &fixture.b, &fixture.b.admin).await;
        let there = store.outside_logins(&elsewhere).await.unwrap();
        assert!(there.iter().all(|login| login.id != new.id));
        let not_there = OutsideLoginFailure::NotThere;
        let change = OutsideLoginChange::default();
        let found = store.outside_login_to_try(&elsewhere, new.id).await;
        assert_eq!(found, failed(not_there));
        let changed = store
            .change_outside_login(&elsewhere, new.id, None, &change)
            .await;
        assert_eq!(changed, failed(not_there));
        let removed = store.remove_outside_login(&elsewhere, new.id, None).await;
        assert_eq!(removed, failed(not_there));

        let member = inside(store, &fixture.a, &fixture.a.member).await;
        let refused = NotAllowed::Permission;
        let found = store.outside_login_to_try(&member, new.id).await;
        assert_eq!(found, Err(refused.into()));
        let tried = store
            .outside_login_tried(&member, new.id, 0, None, now)
            .await;
        assert_eq!(tried, Err(refused.into()));
        let added = store.add_outside_login(&member, &google(), None, now).await;
        assert_eq!(added, Err(refused.into()));
    }
}
