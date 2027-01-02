//! Who comes in by an organization's outside login, as rows (ticket 44, part 2a, refusal R60). Nothing here looks for
//! somebody by an address: an account is found by its issuer and its id there, or not at all.

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::{
    BEGUN_LASTS, BegunOutside, BegunSignIn, BegunTry, CameFrom, Connected, ConnectedAccount, Event,
    FullySignedIn, Granted, KnownServer, MeansVersion, MembershipId, Named, NobodyCame,
    OrganizationId, OutsideAccount, OutsideButton, OutsideLogin, OutsideLoginFailure,
    OutsideLoginId, OutsidePeople, OutsideWay, PersonId, Place, Proven, SignedInBy, UNKNOWN_LASTS,
    UnknownAccount, WAITING_OF_A_NETWORK, WhoseLogins, shown_fingerprint,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::customer_logins::called as taken_as;
use crate::error::{Error, Result};
use crate::means::nobody;
use crate::scope::{AsPerson, System, Tx};
use crate::sessions::{hold, not_disabled, still_open};
use crate::tries::{self, ToNote};

/// Whose login a row names.
fn login(row: &PgRow) -> Result<OutsideLogin> {
    let organization = OrganizationId::from_uuid(row.try_get("organization_id")?);
    let id = OutsideLoginId::from_uuid(row.try_get("login_id")?);
    Ok(OutsideLogin::of(organization, id, row.try_get("edition")?))
}

/// What was begun by a row of `outside_begun`: a try or a sign-in, whichever way the other server speaks. Whoever
/// asks for one names its columns, or a copy that runs while a column is added fails on what it had prepared.
pub(crate) fn begun(row: &PgRow) -> Result<BegunOutside> {
    let (id, sealed) = (row.try_get("id")?, row.try_get("sealed")?);
    let state = row.try_get_unchecked("state_hash")?;
    Ok(match row.try_get("what")? {
        "try" | "saml_try" => BegunOutside::Try(BegunTry {
            id,
            state,
            organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
            login: OutsideLoginId::from_uuid(row.try_get("login_id")?),
            version: row.try_get("version")?,
            person: PersonId::from_uuid(row.try_get("person_id")?),
            sealed,
        }),
        _ => BegunOutside::SignIn(BegunSignIn {
            id,
            state,
            login: login(row)?,
            sealed,
        }),
    })
}

impl Store {
    /// Strangers open the page that this is for.
    async fn buttons(
        self,
        asked: Vec<WhoseLogins>,
    ) -> Result<HashMap<WhoseLogins, Vec<OutsideButton>>> {
        let apps = asked.iter().filter_map(|of| match of {
            WhoseLogins::App(app) => Some(app.as_uuid()),
            _ => None,
        });
        let (apps, asked) = (&apps.collect::<Vec<_>>(), &asked);
        self.system(System::FindApp, |mut tx| async move {
            let owned: Vec<(Uuid, Uuid)> =
                sqlx::query_as("SELECT id, organization_id FROM apps WHERE id = ANY($1)")
                    .bind(apps)
                    .fetch_all(tx.connection())
                    .await?;
            let owned: HashMap<_, _> = owned.into_iter().collect();
            let mut tx = tx.enter(System::Setup).await?;
            // As a list, since there is no smallest UUID.
            let all: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM organizations LIMIT 2")
                .fetch_all(tx.connection())
                .await?;
            let only = <[Uuid; 1]>::try_from(all).ok().map(|[only]| only);
            let whose = |of: &WhoseLogins| match of {
                WhoseLogins::Organization(id) => Some(id.as_uuid()),
                WhoseLogins::App(app) => owned.get(&app.as_uuid()).copied(),
                WhoseLogins::TheOnlyOne => only,
            };
            let organizations: BTreeSet<_> = asked.iter().filter_map(whose).collect();
            let shown = |id: Uuid| {
                // To whom one is open is asked only for an app, and which it takes only of whoever is named.
                let of_app = asked.iter().any(|of| matches!(of, WhoseLogins::App(_)) && whose(of) == Some(id));
                let open_to = if of_app {
                    "ARRAY(SELECT c.app_id FROM customer_logins c WHERE c.login_id = l.id)"
                } else {
                    "'{}'::uuid[]"
                };
                let named = asked.contains(&WhoseLogins::Organization(OrganizationId::from_uuid(id)));
                // Of another's logins it reads those alone that are open to it. What they are called is not read here.
                let takes = format!(
                    "UNION SELECT o.id, c.login_id, '', c.kind, NULL, NULL, NULL, NULL, NULL, o.title::text, '{{}}'::uuid[], true
                    FROM organizations o JOIN customer_logins c ON c.organization_id <> o.id
                    JOIN outside_editions e ON e.login_id = c.login_id
                    WHERE o.id = '{id}' AND o.rules->'methods' ? 'outside_login_of_app'"
                );
                let takes = if named { takes.as_str() } else { "" };
                format!(
                    "SELECT l.organization_id, l.id, l.title::text AS title, l.kind, l.issuer, l.sign_in,
                        l.sign_in_set_at, l.address_in, l.name_in, o.title::text AS place,
                        {open_to} AS open_to, false AS taken
                    FROM outside_logins l JOIN organizations o ON o.id = l.organization_id
                    WHERE l.organization_id = '{id}' AND l.disabled_at IS NULL {takes} ORDER BY 2"
                )
            };
            let mut buttons: HashMap<Uuid, Vec<(OutsideButton, bool, Vec<Uuid>)>> = HashMap::new();
            for row in tx.of_each_organization(&organizations, shown).await? {
                let (Called(title), Called(place)) = (row.try_get("title")?, row.try_get("place")?);
                let login = OutsideLoginId::from_uuid(row.try_get("id")?);
                let kind = crate::outside_settings::kind(&row)?;
                let of = buttons.entry(row.try_get("organization_id")?);
                let (is_taken, open_to): (bool, Vec<Uuid>) =
                    (row.try_get("taken")?, row.try_get("open_to")?);
                let button = OutsideButton {
                    login,
                    title,
                    place,
                    host: kind.host().map(str::to_owned),
                    for_customers: KnownServer::from_kind(kind.as_str()),
                };
                of.or_default().push((button, is_taken, open_to));
            }
            let of = |of: &WhoseLogins| {
                let all = buttons.get(&whose(of)?)?.iter().cloned();
                let shown = all.map(|(button, is_taken, open_to)| {
                    let is_open =
                        matches!(of, WhoseLogins::App(app) if open_to.contains(&app.as_uuid()));
                    let server = button.for_customers.filter(|_| is_taken || is_open);
                    OutsideButton {
                        for_customers: server,
                        title: server.map_or(button.title, |server| server.name().to_owned()),
                        ..button
                    }
                });
                Some((*of, shown.collect()))
            };
            let found = asked.iter().filter_map(of).collect();
            Ok((tx, found))
        })
        .await
    }

    /// `what` says how the other server speaks.
    pub(crate) async fn begin_sign_in(
        &self,
        what: &'static str,
        begun: &BegunSignIn,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let share = &tries::network(from);
        let organization = begun.login.organization();
        self.system(System::SignIn, |mut tx| async move {
            tx.make_room("outside_begun", share, WAITING_OF_A_NETWORK, now)
                .await?;
            let mut tx = tx.in_organization(organization).await?;
            sqlx::query(
                "INSERT INTO outside_begun (id, state_hash, what, organization_id, login_id, edition,
                    sealed, share, expires_at)
                VALUES ($1, $2, $9, $3, $4, $5, $6, $7, $8)",
            )
            .bind(begun.id)
            .bind(begun.state.as_slice())
            .bind(tx.organization())
            .bind(begun.login.id.as_uuid())
            .bind(begun.login.edition)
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

impl OutsidePeople for Store {
    async fn outside_buttons(&self, of: WhoseLogins) -> Result<Vec<OutsideButton>> {
        let found = self.together(|store| &store.pages.outside_buttons, of, Self::buttons);
        Ok(found.await?.unwrap_or_default())
    }

    async fn outside_way(&self, login: OutsideLoginId) -> Result<Option<OutsideWay>> {
        self.system(System::SignIn, |mut tx| async move {
            let of: Option<Uuid> = sqlx::query_scalar(
                "SELECT organization_id FROM outside_editions WHERE login_id = $1",
            )
            .bind(login.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let Some(of) = of.map(OrganizationId::from_uuid) else {
                return Ok((tx, None));
            };
            let mut tx = tx.in_organization(of).await?;
            let now: Option<(Uuid, Called)> = sqlx::query_as(
                "SELECT e.edition, o.title::text FROM outside_logins l
                JOIN outside_editions e ON e.organization_id = l.organization_id AND e.login_id = l.id
                JOIN organizations o ON o.id = l.organization_id
                WHERE l.organization_id = $1 AND l.id = $2 AND l.disabled_at IS NULL",
            )
            .bind(tx.organization())
            .bind(login.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let way = match now {
                None => None,
                Some((edition, Called(place))) => match tx.outside_login_to_try(login).await {
                    Ok(login) => Some(OutsideWay {
                        organization: of,
                        place,
                        edition,
                        login,
                    }),
                    // It was removed in this very moment.
                    Err(why) if why == OutsideLoginFailure::NotThere.into() => None,
                    Err(why) => return Err(why),
                },
            };
            Ok((tx.enter(System::SignIn).await?, way))
        })
        .await
    }

    async fn begin_outside_sign_in(
        &self,
        begun: &BegunSignIn,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.begin_sign_in("sign_in", begun, from, now).await
    }

    async fn take_outside_begun(
        &self,
        state: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<BegunOutside>> {
        self.system(System::SignIn, |mut tx| async move {
            let row = sqlx::query(
                "DELETE FROM outside_begun
                WHERE state_hash = $1 AND what IN ('try', 'sign_in') AND expires_at > $2
                RETURNING id, state_hash, what, organization_id, login_id, edition, version, person_id, sealed",
            )
            .bind(state.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let begun = row.map(|row| begun(&row)).transpose()?;
            Ok((tx, begun))
        })
        .await
    }

    async fn person_of_account(
        &self,
        login: OutsideLogin,
        account: &OutsideAccount,
        now: OffsetDateTime,
    ) -> Result<Option<(PersonId, MeansVersion)>> {
        self.system(System::FindPerson, |mut tx| async move {
            let found: Option<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT id, person_id FROM outside_people
                WHERE organization_id = $1 AND login_id = $2 AND issuer = $3 AND subject = $4
                    AND by_saml = $5",
            )
            .bind(login.organization().as_uuid())
            .bind(login.id.as_uuid())
            .bind(&account.issuer)
            .bind(&account.subject)
            .bind(account.by_saml)
            .fetch_optional(tx.connection())
            .await?;
            // The same is asked where nobody is known: none has the id zero.
            let (id, person) = found.unwrap_or_default();
            let person = found.map(|_| PersonId::from_uuid(person));
            let mut tx = tx.as_person(person.unwrap_or_else(nobody)).await?;
            sqlx::query(
                "UPDATE outside_people SET last_used_at = $3
                WHERE person_id = $1 AND id = $2 AND login_id = $4
                    AND outside_login_stands(login_id, $5, organization_id)",
            )
            .bind(tx.person())
            .bind(id)
            .bind(now)
            .bind(login.id.as_uuid())
            .bind(login.edition)
            .execute(tx.connection())
            .await?;
            // It can have been taken off since, so it is looked at again together with the number.
            let version: Option<i64> = sqlx::query_scalar(
                "SELECT means_version FROM people WHERE id = $1 AND EXISTS (
                    SELECT FROM outside_people WHERE person_id = $1 AND id = $2 AND login_id = $3)",
            )
            .bind(tx.person())
            .bind(id)
            .bind(login.id.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, person.zip(version.map(MeansVersion::from_i64))))
        })
        .await
    }

    async fn keep_unknown_account(
        &self,
        unknown: &UnknownAccount,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let share = &tries::network(from);
        let UnknownAccount { browser, login, .. } = unknown;
        self.system(System::SignIn, |mut tx| async move {
            sqlx::query("DELETE FROM outside_begun WHERE browser_hash = $1 AND login_id = $2")
                .bind(browser.as_slice())
                .bind(login.id.as_uuid())
                .execute(tx.connection())
                .await?;
            tx.make_room("outside_begun", share, WAITING_OF_A_NETWORK, now)
                .await?;
            let mut tx = tx.in_organization(login.organization()).await?;
            sqlx::query(
                "INSERT INTO outside_begun (id, what, organization_id, login_id, edition,
                    browser_hash, sealed, share, expires_at)
                VALUES ($1, 'unknown', $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(unknown.id)
            .bind(tx.organization())
            .bind(login.id.as_uuid())
            .bind(login.edition)
            .bind(browser.as_slice())
            .bind(&unknown.sealed)
            .bind(share.as_slice())
            .bind(now + UNKNOWN_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx.enter(System::SignIn).await?, ()))
        })
        .await
    }

    async fn unknown_account(
        &self,
        id: Uuid,
        now: OffsetDateTime,
    ) -> Result<Option<UnknownAccount>> {
        self.system(System::SignIn, |mut tx| async move {
            let row = sqlx::query(
                "SELECT organization_id, login_id, edition, browser_hash::bytea, sealed
                FROM outside_begun WHERE id = $1 AND what = 'unknown' AND expires_at > $2",
            )
            .bind(id)
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let unknown = |row: PgRow| {
                Ok::<_, Error>(UnknownAccount {
                    id,
                    browser: row.try_get("browser_hash")?,
                    login: login(&row)?,
                    sealed: row.try_get("sealed")?,
                })
            };
            let unknown = row.map(unknown).transpose()?;
            Ok((tx, unknown))
        })
        .await
    }

    async fn take_unknown_account(
        &self,
        unknown: &UnknownAccount,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.system(System::SignIn, |mut tx| async move {
            let taken = tx.take_unknown(unknown, now).await?;
            Ok((tx, taken))
        })
        .await
    }

    async fn connect_account(
        &self,
        by: &FullySignedIn,
        unknown: &UnknownAccount,
        account: &OutsideAccount,
        address: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<Connected> {
        let (person, session) = (by.person(), by.session());
        let login = unknown.login;
        self.system(System::SignIn, |tx| async move {
            let mut tx = tx.as_person(person).await?;
            hold(person).fetch_optional(tx.connection()).await?;
            let enabled = not_disabled(person).fetch_optional(tx.connection()).await?;
            let open = still_open(person, session);
            let open = open.fetch_optional(tx.connection()).await?;
            if enabled != Some(true) || open != Some(true) {
                return Ok((tx.enter(System::SignIn).await?, Connected::SessionOver));
            }
            let Some(place) = tx.belongs_at(login.organization()).await? else {
                return Ok((tx.enter(System::SignIn).await?, Connected::NotAMember));
            };
            // From here on it is used up, whatever comes of it.
            let mut tx = tx.enter(System::SignIn).await?;
            if !tx.take_unknown(unknown, now).await? {
                return Ok((tx, Connected::Over));
            }
            let mut tx = tx.in_organization(login.organization()).await?;
            let title: Option<Called> = sqlx::query_scalar(
                "SELECT l.title::text FROM outside_logins l
                WHERE l.id = $1 AND outside_login_stands(l.id, $2, l.organization_id)",
            )
            .bind(login.id.as_uuid())
            .bind(login.edition)
            .fetch_optional(tx.connection())
            .await?;
            let Some(Called(name)) = title else {
                return Ok((tx.enter(System::SignIn).await?, Connected::Over));
            };
            let mut tx = tx.as_person(person).await?;
            let done = tx.connect(login, account, address, now).await?;
            if done == Connected::Done {
                let login = Named { id: login.id, name };
                let address = address.map(str::to_owned);
                let event = Event::OutsideLoginConnected {
                    login,
                    address,
                    certificate: account.signed_by.map(|one| shown_fingerprint(&one)),
                };
                tx.record(Some(place), None, &event).await?;
            }
            Ok((tx.enter(System::SignIn).await?, done))
        })
        .await
    }

    async fn own_accounts(&self, person: PersonId) -> Result<Vec<ConnectedAccount>> {
        self.as_person(person, |mut tx| async move {
            let accounts = tx.own_accounts().await?;
            Ok((tx, accounts))
        })
        .await
    }

    async fn outside_login_used(
        &self,
        login: OutsideLogin,
        person: PersonId,
        certificate: [u8; 32],
    ) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            let place = tx.belongs_at(login.organization()).await?;
            let (mut tx, called) = tx.called(login.organization(), login.id).await?;
            if let (Some(place), Some(login)) = (place, called) {
                let certificate = shown_fingerprint(&certificate);
                let event = Event::OutsideLoginUsed { login, certificate };
                tx.record(Some(place), None, &event).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn outside_login_refused(
        &self,
        login: OutsideLogin,
        person: PersonId,
        reference: &str,
    ) -> Result<()> {
        let one = ToNote {
            what: "outside_login_refused",
            owner: Some(login.organization()),
            app: None,
            person: Some(person),
            from: None,
        };
        if !self.memory.is_noted(one, OffsetDateTime::now_utc()) {
            return Ok(());
        }
        self.as_person(person, |mut tx| async move {
            let membership: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM memberships WHERE person_id = $1 AND organization_id = $2",
            )
            .bind(tx.person())
            .bind(login.organization().as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let (mut tx, called) = tx.called(login.organization(), login.id).await?;
            if let (Some(membership), Some(login_there)) = (membership, called) {
                let place = Place {
                    organization: login.organization(),
                    membership: MembershipId::from_uuid(membership),
                };
                let event = Event::OutsideLoginRefused { login: login_there };
                tx.record(Some(place), Some(reference), &event).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn outside_login_failed(
        &self,
        login: OutsideLogin,
        why: &NobodyCame,
        reference: &str,
        from: Option<CameFrom>,
    ) -> Result<()> {
        let one = ToNote {
            what: "outside_login_failed",
            owner: Some(login.organization()),
            app: None,
            person: None,
            from,
        };
        // Everybody who comes while a server is away would write a line of their own.
        if !self.memory.is_noted(one, OffsetDateTime::now_utc()) {
            return Ok(());
        }
        self.in_organization(login.organization(), |mut tx| async move {
            let title: Option<Called> =
                sqlx::query_scalar("SELECT title::text FROM outside_logins WHERE id = $1")
                    .bind(login.id.as_uuid())
                    .fetch_optional(tx.connection())
                    .await?;
            if let Some(Called(name)) = title {
                let event = Event::OutsideLoginFailed {
                    login: Named { id: login.id, name },
                    why: why.fault.clone(),
                    brought_by_browser: why.brought_by_browser,
                };
                tx.record_for(None, reference, &event).await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

impl Tx<System> {
    /// Whether it was there, for this browser and for the login as it is now. Of two at once the second waits, and finds
    /// none.
    async fn take_unknown(
        &mut self,
        unknown: &UnknownAccount,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let taken = sqlx::query(
            "DELETE FROM outside_begun WHERE id = $1 AND what = 'unknown' AND browser_hash = $2
                AND edition = $3 AND expires_at > $4",
        )
        .bind(unknown.id)
        .bind(unknown.browser.as_slice())
        .bind(unknown.login.edition)
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(taken.rows_affected() == 1)
    }
}

impl Tx<AsPerson> {
    /// What this login of an organization is called, which a person does not read by themselves. None once it is
    /// removed.
    async fn called(
        self,
        organization: OrganizationId,
        login: OutsideLoginId,
    ) -> Result<(Self, Option<Named<OutsideLoginId>>)> {
        let person = PersonId::from_uuid(self.person());
        let mut there = self.in_organization(organization).await?;
        let title: Option<Called> =
            sqlx::query_scalar("SELECT title::text FROM outside_logins WHERE id = $1")
                .bind(login.as_uuid())
                .fetch_optional(there.connection())
                .await?;
        let named = title.map(|Called(name)| Named { id: login, name });
        Ok((there.as_person(person).await?, named))
    }

    /// The outside login of the organization that somebody opens an app by, for its log.
    pub(crate) async fn login_of(
        self,
        granted: &Granted,
    ) -> Result<(Self, Option<Named<OutsideLoginId>>)> {
        let organization = granted.place().organization;
        let by = granted
            .proofs()
            .iter()
            .find_map(|proof| match proof.proven {
                Proven::SignIn(SignedInBy::OutsideLogin(login)) => Some(login),
                _ => None,
            });
        match by.map(|login| (login, login.taken_from())) {
            Some((login, Some(server))) => Ok((self, Some(taken_as(login, server)))),
            Some((login, None)) => self.called(organization, login.id).await,
            None => Ok((self, None)),
        }
    }

    /// Their membership of it, if they belong there now.
    async fn belongs_at(&mut self, organization: OrganizationId) -> Result<Option<Place>> {
        let membership: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM memberships
            WHERE person_id = $1 AND organization_id = $2 AND ended_at IS NULL",
        )
        .bind(self.person())
        .bind(organization.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(membership.map(|membership| Place {
            organization,
            membership: MembershipId::from_uuid(membership),
        }))
    }

    /// Each statement looks by itself whether the login stands, so that it cannot end between the look and the row.
    pub(crate) async fn connect(
        &mut self,
        login: OutsideLogin,
        account: &OutsideAccount,
        address: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<Connected> {
        const TAKEN_UP: &str =
            "UPDATE outside_people SET login_id = $4, address = $7, connected_at = $8, last_used_at = NULL
            WHERE person_id = $1 AND organization_id = $2 AND issuer = $5 AND subject = $6 AND by_saml = $10
                AND outside_login_stands($4, $3, $2) AND $9::uuid IS NOT NULL";
        // Somebody else's row is not seen here, only that there is one.
        const NEW: &str = "INSERT INTO outside_people (id, person_id, organization_id, login_id,
                issuer, subject, address, connected_at, by_saml)
            SELECT $9, $1, $2, $4, $5, $6, $7, $8, $10 WHERE outside_login_stands($4, $3, $2)
            ON CONFLICT ON CONSTRAINT outside_people_account_key DO NOTHING";
        for sql in [TAKEN_UP, NEW] {
            let done = sqlx::query(sql)
                .bind(self.person())
                .bind(login.organization().as_uuid())
                .bind(login.edition)
                .bind(login.id.as_uuid())
                .bind(&account.issuer)
                .bind(&account.subject)
                .bind(address)
                .bind(now)
                .bind(Uuid::now_v7())
                .bind(account.by_saml)
                .execute(self.connection())
                .await?;
            if done.rows_affected() == 1 {
                return Ok(Connected::Done);
            }
        }
        let stands: bool = sqlx::query_scalar("SELECT outside_login_stands($1, $2, $3)")
            .bind(login.id.as_uuid())
            .bind(login.edition)
            .bind(login.organization().as_uuid())
            .fetch_one(self.connection())
            .await?;
        Ok(if stands {
            Connected::SomebodyElses
        } else {
            Connected::Over
        })
    }

    /// See [`OutsidePeople::own_accounts`].
    pub(crate) async fn own_accounts(&mut self) -> Result<Vec<ConnectedAccount>> {
        let rows = sqlx::query(
            "SELECT p.id, p.organization_id, p.login_id, p.address, p.subject, p.connected_at,
                p.last_used_at, m.id AS membership_id, m.ended_at IS NULL AS belongs
            FROM outside_people p JOIN memberships m USING (organization_id, person_id)
            WHERE p.person_id = $1 AND p.login_id IS NOT NULL ORDER BY p.connected_at, p.id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let organizations = rows.iter().map(|row| row.try_get("organization_id"));
        let organizations: BTreeSet<Uuid> = organizations.collect::<Result<_, _>>()?;
        if organizations.is_empty() {
            return self.taken_accounts().await;
        }
        // What a login is called is its organization's, and a person reads none of it.
        let named = |id: Uuid| {
            format!(
                "SELECT l.id, l.title::text AS title, o.title::text AS place, l.disabled_at IS NULL AS is_on
                FROM outside_logins l JOIN organizations o ON o.id = l.organization_id
                WHERE l.organization_id = '{id}'"
            )
        };
        let mut logins = HashMap::new();
        for row in self.of_each_organization(&organizations, named).await? {
            let (Called(name), Called(place)) = (row.try_get("title")?, row.try_get("place")?);
            let is_on: bool = row.try_get("is_on")?;
            logins.insert(row.try_get::<Uuid, _>("id")?, (name, place, is_on));
        }
        let mut accounts = Vec::new();
        for row in &rows {
            let login: Uuid = row.try_get("login_id")?;
            let Some((name, place, is_on)) = logins.get(&login).cloned() else {
                continue;
            };
            accounts.push(ConnectedAccount {
                id: row.try_get("id")?,
                organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
                membership: MembershipId::from_uuid(row.try_get("membership_id")?),
                login: Named {
                    id: OutsideLoginId::from_uuid(login),
                    name,
                },
                place,
                address: row.try_get("address")?,
                subject: row.try_get("subject")?,
                connected_at: row.try_get("connected_at")?,
                last_used_at: row.try_get("last_used_at")?,
                lets_in: is_on && row.try_get("belongs")?,
            });
        }
        accounts.extend(self.taken_accounts().await?);
        accounts.sort_by_key(|one| (one.connected_at, one.id));
        Ok(accounts)
    }

    /// From here on the account gets nobody in, behind [`hold`]. The row stays, so that whoever is ended later is
    /// known by it still. What the login proved in a session that goes on is gone too, as with a password. The sign-ins
    /// to that organization's apps end, also those that outlast signing out, as when an admin removes it: ADR 0007.
    pub(crate) async fn take_account_off(&mut self, account: &ConnectedAccount) -> Result<()> {
        for sql in [
            "UPDATE outside_people SET login_id = NULL WHERE person_id = $1 AND id = $2",
            "UPDATE taken_accounts SET is_off = true WHERE person_id = $1 AND id = $2",
        ] {
            let off = sqlx::query(sql).bind(self.person()).bind(account.id);
            off.execute(self.connection()).await?;
        }
        sqlx::query("DELETE FROM session_proofs WHERE person_id = $1 AND outside_login_id = $2")
            .bind(self.person())
            .bind(account.login.id.as_uuid())
            .execute(self.connection())
            .await?;
        sqlx::query("SELECT end_admissions_of($1, $2)")
            .bind(self.person())
            .bind(account.membership.as_uuid())
            .execute(self.connection())
            .await?;
        let event = Event::OutsideLoginDisconnected {
            login: account.login.clone(),
            address: account.address.clone(),
        };
        self.record(Some(account.place()), None, &event).await
    }

    /// The same for all of them.
    pub(crate) async fn take_accounts_off(&mut self) -> Result<()> {
        for account in self.own_accounts().await? {
            self.take_account_off(&account).await?;
        }
        // Also at an organization that has ended, and can be brought back.
        for sql in [
            "UPDATE outside_people SET login_id = NULL WHERE person_id = $1",
            "UPDATE taken_accounts SET is_off = true WHERE person_id = $1",
        ] {
            let off = sqlx::query(sql).bind(self.person());
            off.execute(self.connection()).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use hallkeep_core::{
        Acting, Changed, Means, MeansChange, OutsideLogins, SessionId, Sessions, SignInRefusal,
        SignedInBy, decide_fully_signed_in,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::{Fixture, Member, Side, end_membership};

    const ISSUER: &str = "https://login.northwind.example";
    const BROWSER: [u8; 32] = [8; 32];

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    pub(crate) fn account(subject: &str) -> OutsideAccount {
        OutsideAccount {
            issuer: ISSUER.to_owned(),
            subject: subject.to_owned(),
            by_saml: false,
            signed_by: None,
        }
    }

    async fn full(store: &Store, member: &Member) -> FullySignedIn {
        let decided = decide_fully_signed_in(store, member.person, member.session, now());
        decided.await.unwrap().expect("they have just signed in")
    }

    pub(crate) async fn came(store: &Store, login: OutsideLogin) -> UnknownAccount {
        let unknown = UnknownAccount {
            id: Uuid::now_v7(),
            browser: BROWSER,
            login,
            sealed: b"sealed".to_vec(),
        };
        let kept = store.keep_unknown_account(&unknown, None, now()).await;
        kept.unwrap();
        unknown
    }

    /// Somebody comes with this account, and says that it is theirs.
    pub(crate) async fn connects(
        store: &Store,
        member: &Member,
        login: OutsideLogin,
        subject: &str,
    ) -> Connected {
        let unknown = came(store, login).await;
        let (by, account) = (full(store, member).await, account(subject));
        let address = Some("robin@example.com");
        let done = store.connect_account(&by, &unknown, &account, address, now());
        done.await.unwrap()
    }

    async fn whose(store: &Store, login: OutsideLogin, subject: &str) -> Option<PersonId> {
        let found = store
            .person_of_account(login, &account(subject), now())
            .await;
        found.unwrap().map(|(person, _)| person)
    }

    /// Refusal R60: an account is one person's here. Nobody else gets it by asking, not in the same moment either,
    /// and what it is connected to elsewhere is told to nobody.
    #[tokio::test]
    async fn an_account_is_one_persons_in_each_organization() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        assert_eq!(whose(store, a.outside, "0042").await, None);
        assert_eq!(
            connects(store, &a.member, a.outside, "0042").await,
            Connected::Done
        );
        let robin = Some(a.member.person);
        assert_eq!(whose(store, a.outside, "0042").await, robin);
        let theirs = connects(store, &a.admin, a.outside, "0042").await;
        assert_eq!(theirs, Connected::SomebodyElses);
        assert_eq!(whose(store, a.outside, "0042").await, robin);
        // Letter for letter, and at that server alone.
        for other in ["42", "0042 ", ""] {
            assert_eq!(whose(store, a.outside, other).await, None, "{other}");
        }
        let elsewhere = OutsideAccount {
            issuer: format!("{ISSUER}/"),
            ..account("0042")
        };
        let found = store.person_of_account(a.outside, &elsewhere, now()).await;
        assert_eq!(found, Ok(None));
        // Another organization has a login at the same server. There it is free, for somebody else too, and
        // neither hears of the other.
        assert_eq!(whose(store, b.outside, "0042").await, None);
        assert_eq!(
            connects(store, &b.member, b.outside, "0042").await,
            Connected::Done
        );
        assert_eq!(whose(store, b.outside, "0042").await, Some(b.member.person));
        assert_eq!(whose(store, a.outside, "0042").await, robin);

        let mut all = JoinSet::new();
        for member in [&a.member, &a.admin, &a.shared]
            .into_iter()
            .cycle()
            .take(12)
        {
            let (store, login) = (store.clone(), a.outside);
            let unknown = UnknownAccount {
                browser: tries::person(PersonId::new()),
                id: Uuid::now_v7(),
                login,
                sealed: vec![1],
            };
            store
                .keep_unknown_account(&unknown, None, now())
                .await
                .unwrap();
            let by = full(&store, member).await;
            all.spawn(async move {
                let account = account("race");
                let done = store.connect_account(&by, &unknown, &account, None, now());
                (by.person(), done.await.unwrap())
            });
        }
        let all = all.join_all().await;
        let is = whose(store, a.outside, "race").await.expect("one of them");
        for (person, done) in all {
            let expected = if person == is {
                Connected::Done
            } else {
                Connected::SomebodyElses
            };
            assert_eq!(done, expected);
        }
    }

    /// Refusal R60: somebody connects nothing where they do not belong, by a login that is another one by now, in a
    /// session that is over, or twice with one coming.
    #[tokio::test]
    async fn nothing_is_connected_but_by_whoever_belongs_there_as_it_is_now() {
        const LOGIN: &str = "UPDATE outside_logins SET";
        for (change, expected) in [
            ("SELECT".to_owned(), Connected::Done),
            (format!("{LOGIN} disabled_at = now()"), Connected::Over),
            (format!("{LOGIN} client_id = 'another' WHERE NOT by_saml"), Connected::Over),
            (format!("{LOGIN} title = 'Another'"), Connected::Done),
            ("DELETE FROM outside_logins".to_owned(), Connected::Over),
            (
                "UPDATE outside_begun SET expires_at = now() - interval '1 hour' WHERE what = 'unknown'".to_owned(),
                Connected::Over,
            ),
            (
                "UPDATE sessions SET revoked_at = now()".to_owned(),
                Connected::SessionOver,
            ),
            (
                "UPDATE people SET disabled_at = now()".to_owned(),
                Connected::SessionOver,
            ),
            ("ended".to_owned(), Connected::NotAMember),
        ] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let by = full(store, &a.shared).await;
            let unknown = came(store, a.outside).await;
            if change == "ended" {
                let by = Acting::operator(a.organization);
                end_membership(store, &by, a.shared.membership)
                    .await
                    .unwrap();
            } else {
                fixture.database.run(change.clone()).await;
            }
            let account = account("0042");
            let connect = || store.connect_account(&by, &unknown, &account, None, now());
            assert_eq!(connect().await, Ok(expected), "{change}");
            let there = "SELECT count(*) FROM outside_people WHERE subject = '0042'";
            let is_there = u8::from(expected == Connected::Done).to_string();
            assert_eq!(fixture.database.value(there).await, is_there, "{change}");
            if expected == Connected::Done {
                assert_eq!(connect().await, Ok(Connected::Over), "twice");
                let noted = "SELECT concat(kind, actor_id) FROM audit_log ORDER BY id DESC LIMIT 1";
                let noted = fixture.database.value(noted).await;
                assert_eq!(
                    noted,
                    format!("outside_login_connected{}", a.shared.membership)
                );
            }
        }
        // What waits is of the login as it was when they came, whatever is said of it later.
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let unknown = came(store, a.outside).await;
        let change = format!("{LOGIN} client_id = 'another' WHERE NOT by_saml");
        fixture.database.run(change).await;
        let edition = format!(
            "SELECT edition FROM outside_editions WHERE login_id = '{}'",
            a.outside.id
        );
        let edition = fixture.database.value(edition).await.parse().unwrap();
        let unknown = UnknownAccount {
            login: OutsideLogin::of(a.organization, a.outside.id, edition),
            ..unknown
        };
        let by = full(store, &a.member).await;
        let account = account("0042");
        let done = store.connect_account(&by, &unknown, &account, None, now());
        assert_eq!(done.await, Ok(Connected::Over));
        // By a login of an organization that they are not of.
        let fixture = Fixture::create().await;
        let theirs = connects(&fixture.store, &fixture.a.member, fixture.b.outside, "1");
        assert_eq!(theirs.await, Connected::NotAMember);
    }

    /// Refusal R60: whoever was ended is found by their account still, and gets no session by it, also when somebody
    /// else has the address by now. Once the login is gone nobody is found by it, and the row stays.
    #[tokio::test]
    async fn whoever_was_ended_is_known_again_and_stays_out() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        assert_eq!(
            connects(store, &a.member, a.outside, "0042").await,
            Connected::Done
        );
        let comes = async |cookie| {
            let found = store
                .person_of_account(a.outside, &account("0042"), now())
                .await;
            let (person, version) = found.unwrap().expect("they are known");
            let by = SignedInBy::OutsideLogin(a.outside);
            let by = hallkeep_core::JustShown::new(by, version);
            store
                .start_session(person, by, [cookie; 32], now())
                .await
                .unwrap()
        };
        let session: Result<SessionId, _> = comes(1).await;
        assert!(session.is_ok());
        end_membership(
            store,
            &Acting::operator(a.organization),
            a.member.membership,
        )
        .await
        .unwrap();
        assert_eq!(comes(2).await, Err(SignInRefusal::NotAMember));

        fixture.database.run("DELETE FROM outside_logins").await;
        assert_eq!(whose(store, a.outside, "0042").await, None);
        let row =
            "SELECT concat(login_id IS NULL, person_id) FROM outside_people WHERE subject = '0042'";
        let expected = format!("t{}", a.member.person.as_uuid());
        assert_eq!(fixture.database.value(row).await, expected);
    }

    /// Their own account, by the same server under another login, is taken up again. Nobody else's is.
    #[tokio::test]
    async fn an_account_whose_login_went_is_taken_up_by_the_same_person_alone() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        assert_eq!(
            connects(store, &a.member, a.outside, "0042").await,
            Connected::Done
        );
        fixture.database.run("DELETE FROM outside_logins").await;
        let another = fixture.database.outside_login(a.organization).await;
        assert_eq!(whose(store, another, "0042").await, None);
        let theirs = connects(store, &a.admin, another, "0042").await;
        assert_eq!(theirs, Connected::SomebodyElses);
        assert_eq!(
            connects(store, &a.member, another, "0042").await,
            Connected::Done
        );
        assert_eq!(whose(store, another, "0042").await, Some(a.member.person));
    }

    /// Refusal R68: whoever has one name at a server by both ways it speaks connects the one, and the other stays as
    /// it is.
    #[tokio::test]
    async fn an_account_by_saml_is_not_taken_up_by_another_way() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let done = connects(store, &a.member, a.outside, "0042").await;
        assert_eq!(done, Connected::Done);
        let (person, of) = (a.member.person.as_uuid(), a.organization);
        let by_saml = format!(
            "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at, by_saml)
            SELECT gen_random_uuid(), p.organization_id, p.person_id, l.id, p.issuer, p.subject, '2026-01-01', true
            FROM outside_people p JOIN outside_logins l USING (organization_id)
            WHERE p.subject = '0042' AND p.person_id = '{person}' AND p.organization_id = '{of}' AND l.by_saml"
        );
        fixture.database.run(by_saml).await;
        let left =
            "SELECT count(*) FROM outside_people p JOIN outside_logins l ON l.id = p.login_id
            WHERE p.subject = '0042' AND p.by_saml AND l.by_saml AND p.connected_at = '2026-01-01'";
        assert_eq!(fixture.database.value(left).await, "1");
        let again = connects(store, &a.member, a.outside, "0042").await;
        assert_eq!(again, Connected::Done);
        assert_eq!(fixture.database.value(left).await, "1");
    }

    /// Refusal R68: a server that speaks both ways can call two people the same, one in each. Each of them comes in as
    /// themselves, by their own way alone.
    #[tokio::test]
    async fn two_people_of_one_name_come_in_by_their_own_way_each() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let id = "SELECT id FROM outside_logins WHERE by_saml AND organization_id =";
        let id = fixture.database.value(format!("{id} '{}'", a.organization));
        let id: OutsideLoginId = id.await.parse().unwrap();
        let on = format!("UPDATE outside_logins SET disabled_at = NULL WHERE id = '{id}'");
        fixture.database.run(on).await;
        let edition = format!("SELECT edition FROM outside_editions WHERE login_id = '{id}'");
        let edition = fixture.database.value(edition).await.parse().unwrap();
        let by_saml = OutsideLogin::of(a.organization, id, edition);
        let named = |by_saml| OutsideAccount {
            by_saml,
            ..account("0042")
        };
        let both = [(a.outside, false, &a.member), (by_saml, true, &a.shared)];
        for (login, way, member) in both {
            let by = full(store, member).await;
            // What it says of the way is held against the login.
            for (says, connects) in [(!way, false), (way, true)] {
                let (unknown, account) = (came(store, login).await, named(says));
                let done = store.connect_account(&by, &unknown, &account, None, now());
                assert_eq!(done.await == Ok(Connected::Done), connects);
            }
        }
        for (login, way, member) in both {
            for asked in [true, false] {
                let found = store.person_of_account(login, &named(asked), now()).await;
                let found = found.unwrap().map(|(person, _)| person);
                assert_eq!(found, (asked == way).then_some(member.person));
            }
        }
    }

    /// Refusal R60: somebody sees every account that gets somebody in as them, and none of anybody else's. One that they
    /// take off gets nobody in from then on, is nobody else's, and is theirs again only when they connect it.
    #[tokio::test]
    async fn an_account_is_listed_and_taken_off_by_its_person_alone() {
        let fixture = Fixture::create().await;
        fixture.database.run("DELETE FROM outside_people").await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        for (member, login, subject) in [
            (&a.shared, a.outside, "here"),
            (&b.shared, b.outside, "there"),
            (&a.member, a.outside, "another's"),
        ] {
            let done = connects(store, member, login, subject).await;
            assert_eq!(done, Connected::Done);
        }
        let person = a.shared.person;
        let listed = async || {
            let all = store.own_accounts(person).await.unwrap();
            let said = |one: &ConnectedAccount| {
                let used = one.last_used_at.is_some();
                format!("{} {} {} {used}", one.subject, one.place, one.lets_in)
            };
            all.iter().map(said).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(whose(store, a.outside, "here").await, Some(person));
        assert_eq!(
            listed().await,
            "here Organization a true true, there Organization b true false"
        );
        // It says so where one gets nobody in for now, since that can change without them.
        let off = format!(
            "UPDATE outside_logins SET disabled_at = now() WHERE id = '{}'",
            b.outside.id
        );
        fixture.database.run(off).await;
        let by = Acting::operator(a.organization);
        end_membership(store, &by, a.shared.membership)
            .await
            .unwrap();
        assert_eq!(
            listed().await,
            "here Organization a false true, there Organization b false false"
        );
        let fixture = Fixture::create().await;
        fixture.database.run("DELETE FROM outside_people").await;
        let (store, a) = (&fixture.store, &fixture.a);
        assert_eq!(
            connects(store, &a.member, a.outside, "0042").await,
            Connected::Done
        );
        let (found, version) = store
            .person_of_account(a.outside, &account("0042"), now())
            .await
            .unwrap()
            .unwrap();
        let comes = async |cookie, version| {
            let by = SignedInBy::OutsideLogin(a.outside);
            let by = hallkeep_core::JustShown::new(by, version);
            store.start_session(found, by, [cookie; 32], now()).await
        };
        assert!(comes(1, version).await.unwrap().is_ok());
        let id = store.own_accounts(found).await.unwrap()[0].id;
        let take_off = MeansChange::TakeAccountOff { id };
        let other = full(store, &a.admin).await;
        let done = store.change_means(&other, &take_off, now()).await;
        assert_eq!(done, Ok(Changed::Gone));
        assert_eq!(whose(store, a.outside, "0042").await, Some(found));

        // The session that goes on has both.
        let proves = format!(
            "INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                outside_login_id, outside_edition)
            SELECT gen_random_uuid(), '{}', '{}', 'outside_login', organization_id, now(), login_id, edition
            FROM outside_editions WHERE login_id = '{}'",
            a.member.session.as_uuid(),
            found.as_uuid(),
            a.outside.id
        );
        fixture.database.run(proves).await;
        let by = full(store, &a.member).await;
        let done = store.change_means(&by, &take_off, now()).await;
        assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
        assert_eq!(whose(store, a.outside, "0042").await, None);
        assert_eq!(store.own_accounts(found).await, Ok(vec![]));
        // Whoever had come by it is out, and so is whoever was on the way in.
        let late = comes(2, version).await.unwrap();
        assert_eq!(late, Err(SignInRefusal::OutsideLoginChanged));
        let open = format!(
            "SELECT string_agg(id::text, ',') FROM sessions WHERE person_id = '{}' AND revoked_at IS NULL",
            found.as_uuid()
        );
        let own = a.member.session.as_uuid().to_string();
        assert_eq!(fixture.database.value(open).await, own);
        let proofs = format!(
            "SELECT string_agg(method, ',') FROM session_proofs WHERE session_id = '{own}'"
        );
        assert_eq!(fixture.database.value(proofs).await, "passkey");
        let noted = "SELECT concat(kind, details #>> '{login,name}', actor_id) FROM audit_log
            WHERE organization_id IS NOT NULL ORDER BY id DESC LIMIT 1";
        let title = "SELECT title FROM outside_logins ORDER BY organization_id = (
            SELECT organization_id FROM outside_people) DESC LIMIT 1";
        let title = fixture.database.value(title).await;
        assert_eq!(
            fixture.database.value(noted).await,
            format!("outside_login_disconnected{title}{}", a.member.membership)
        );
        let done = store.change_means(&by, &take_off, now()).await;
        assert_eq!(done, Ok(Changed::Gone));
        let theirs = connects(store, &a.admin, a.outside, "0042").await;
        assert_eq!(theirs, Connected::SomebodyElses);
        assert_eq!(
            connects(store, &a.member, a.outside, "0042").await,
            Connected::Done
        );
        assert_eq!(whose(store, a.outside, "0042").await, Some(found));

        // By no statement of theirs does one come back while the login is off.
        let off = "UPDATE outside_people SET login_id = NULL; UPDATE outside_logins SET disabled_at = now()";
        fixture.database.run(off).await;
        let again = store.as_person(found, |mut tx| async move {
            let sql = format!("UPDATE outside_people SET login_id = '{}'", a.outside.id);
            let done = tx.connection().execute(AssertSqlSafe(sql)).await;
            done.map_err(Error::from)?;
            Ok::<_, Error>((tx, ()))
        });
        let state = "42501".to_owned();
        assert_eq!(again.await, Err(Error::Refused { state }));
    }

    /// Somebody comes back with this account at the moment in which it is taken off, just after that and before anybody
    /// can see it. They are not known.
    pub(crate) async fn comes_as_it_goes(
        fixture: &Fixture,
        login: OutsideLogin,
        subject: &str,
        goes: impl Future<Output = ()>,
    ) {
        let (store, database) = (&fixture.store, &fixture.database);
        assert!(whose(store, login, subject).await.is_some());
        // Only the order is made: both wait for the row, and whoever takes it off came first.
        let mut other = database.superuser().await;
        let hold = "BEGIN; SELECT id FROM outside_people FOR UPDATE";
        other.execute(hold).await.unwrap();
        let comes = async {
            database.until_one_waits().await;
            whose(store, login, subject).await
        };
        let lets_go = async {
            database.until_waiting(2, || false).await;
            other.execute("COMMIT").await.unwrap();
        };
        let ((), came, ()) = tokio::join!(goes, comes, lets_go);
        assert_eq!(came, None);
    }

    #[tokio::test]
    async fn nobody_comes_in_by_an_account_that_is_taken_off_meanwhile() {
        let fixture = Fixture::create().await;
        fixture.database.run("DELETE FROM outside_people").await;
        let (store, a) = (&fixture.store, &fixture.a);
        let member = &a.member;
        let done = connects(store, member, a.outside, "0042").await;
        assert_eq!(done, Connected::Done);
        let id = store.own_accounts(member.person).await.unwrap()[0].id;
        let by = decide_fully_signed_in(store, member.person, member.session, now()).await;
        let by = by.unwrap().unwrap();
        comes_as_it_goes(&fixture, a.outside, "0042", async {
            let off = MeansChange::TakeAccountOff { id };
            let done = store.change_means(&by, &off, now()).await;
            assert!(matches!(done, Ok(Changed::Done(_))), "{done:?}");
        })
        .await;
    }

    /// Refusal R60: the program turns no login on that was not tried as it is now, whatever it says to the database.
    /// That only one of its changes does at all is held by `changes::one_change_turns_an_outside_login_on`.
    #[tokio::test]
    async fn the_program_cannot_turn_on_what_was_not_tried() {
        const ON: &str = "SELECT count(*) FROM outside_logins WHERE disabled_at IS NULL";
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        fixture
            .database
            .run("UPDATE outside_logins SET disabled_at = now()")
            .await;
        let new = format!(
            "INSERT INTO outside_logins (id, organization_id, kind, title)
            VALUES (gen_random_uuid(), '{}', 'google', 'Google')",
            a.organization
        );
        let tried_and_new = new
            .replace("kind,", "tried_at, kind,")
            .replace("'google'", "now(), 'google'");
        let too_late = "UPDATE outside_logins SET disabled_at = NULL, tried_at = now(), client_id = 'another' WHERE NOT by_saml";
        let on = "UPDATE outside_logins SET disabled_at = NULL WHERE NOT by_saml";
        for sql in [on, &new, &tried_and_new, too_late] {
            let tried = store.in_organization(a.organization, |mut tx| async move {
                let sql = AssertSqlSafe(sql.to_owned());
                tx.connection().execute(sql).await.map_err(Error::from)?;
                Ok::<_, Error>((tx, ()))
            });
            let state = "23001".to_owned();
            assert_eq!(tried.await, Err(Error::Refused { state }), "{sql}");
        }
        assert_eq!(fixture.database.value(ON).await, "0");
        assert_eq!(store.outside_way(a.outside.id).await, Ok(None));
        let of = WhoseLogins::Organization(a.organization);
        assert_eq!(store.outside_buttons(of).await, Ok(Vec::new()));
        // Once it was tried it can be on, and is not off by another secret.
        let tried = "UPDATE outside_logins SET tried_at = now() WHERE NOT by_saml";
        fixture.database.run(tried).await;
        let turned_on = store.in_organization(a.organization, |mut tx| async move {
            tx.connection().execute(on).await.map_err(Error::from)?;
            let secret = "UPDATE outside_secrets SET sealed = 'another'";
            tx.connection().execute(secret).await.map_err(Error::from)?;
            Ok::<_, Error>((tx, ()))
        });
        assert_eq!(turned_on.await, Ok(()));
        assert!(store.outside_way(a.outside.id).await.unwrap().is_some());
    }

    /// A page shows the logins of the organization that it is for, and of no other, and only those that are on.
    #[tokio::test]
    async fn a_button_is_of_the_one_organization_and_turned_on() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let shown = async |of| {
            let shown = store.outside_buttons(of).await.unwrap();
            shown.into_iter().map(|one| one.login).collect::<Vec<_>>()
        };
        let of = |side: &Side| WhoseLogins::Organization(side.organization);
        assert_eq!(shown(of(a)).await, [a.outside.id]);
        assert_eq!(shown(WhoseLogins::App(b.app)).await, [b.outside.id]);
        // There are two organizations.
        assert_eq!(shown(WhoseLogins::TheOnlyOne).await, []);
        let off = "UPDATE outside_logins SET disabled_at = now()";
        fixture.database.run(off).await;
        assert_eq!(shown(of(a)).await, []);
    }

    /// Refusal R60: what was begun as a try never comes back as a sign-in, nor the other way round, and each counts
    /// once.
    #[tokio::test]
    async fn a_try_and_a_sign_in_are_never_taken_for_each_other() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let sign_in = BegunSignIn {
            id: Uuid::now_v7(),
            state: [1; 32],
            login: a.outside,
            sealed: vec![1],
        };
        let kept = store.begin_outside_sign_in(&sign_in, None, now()).await;
        kept.unwrap();
        let a_try = BegunTry {
            id: Uuid::now_v7(),
            state: [2; 32],
            organization: a.organization,
            login: a.outside.id,
            version: 7,
            person: a.admin.person,
            sealed: vec![2],
        };
        store.begin_outside_try(&a_try, now()).await.unwrap();
        came(store, a.outside).await;
        let (sign_in, a_try) = (BegunOutside::SignIn(sign_in), BegunOutside::Try(a_try));
        for (state, is) in [([1; 32], sign_in), ([2; 32], a_try)] {
            let later = now() + BEGUN_LASTS;
            assert_eq!(store.take_outside_begun(state, later).await, Ok(None));
            assert_eq!(store.take_outside_begun(state, now()).await, Ok(Some(is)));
            assert_eq!(store.take_outside_begun(state, now()).await, Ok(None));
        }
        // The database holds each kind to what it is, whatever writes it.
        let mut superuser = fixture.database.superuser().await;
        for change in [
            "person_id = NULL",
            "edition = gen_random_uuid()",
            "what = 'sign_in'",
        ] {
            let sql = format!("UPDATE outside_begun SET {change} WHERE what = 'try'");
            assert!(
                superuser.execute(AssertSqlSafe(sql)).await.is_err(),
                "{change}"
            );
        }
    }
}
