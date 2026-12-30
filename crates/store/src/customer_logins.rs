//! The login of whoever makes an app, opened to the customers of that app (ticket 44, part 6, refusals R51 and R60).
//! What it proves is in [`crate::sessions`]. Whether it says anything to a customer is asked of the database alone, by
//! `taken_login_server()`, and whether the customer wants it of the customer's own rules.

use std::collections::BTreeSet;

use hallkeep_core::{
    Acting, AppId, AtApp, ByAccount, Connected, ConnectedAccount, CustomerLogins, Event,
    FullySignedIn, KnownAtApp, KnownServer, MeansVersion, MembershipId, Method, Named,
    OrganizationId, OutsideAccount, OutsideLogin, OutsideLoginFailure, OutsideLoginId,
    OutsideLoginSettings, Permission, PersonId, Place, Ref, Rules, SignedUp, ToCustomers,
};
use serde_json::Value;
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::error::Result;
use crate::means::nobody;
use crate::outside_settings::named;
use crate::scope::{AsPerson, InOrganization, System, Tx};
use crate::sessions::{hold, not_disabled, still_open};
use crate::tokens::Ended;

impl CustomerLogins for Store {
    async fn open_to_customers(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        app: &Ref<AppId>,
        to: ToCustomers<'_>,
    ) -> Result<OutsideLoginSettings> {
        let needs = Permission::ChangeOrganization;
        if matches!(to, ToCustomers::Closed) {
            // Whoever closes it goes before all who wait, as whoever turns it off.
            return self
                .take_away(by, needs, |mut tx, _| async move {
                    let is = tx.open_login(by, login, app, to).await?;
                    // What it proved is held against this row.
                    Ok((tx, is, Ended::by_the_database()))
                })
                .await;
        }
        self.change(by, needs, |mut tx, _| async move {
            let is = tx.open_login(by, login, app, to).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn person_at_app(
        &self,
        login: OutsideLogin,
        account: &OutsideAccount,
        at: AtApp,
        now: OffsetDateTime,
    ) -> Result<Option<KnownAtApp>> {
        self.system(System::FindPerson, |mut tx| async move {
            let found: Option<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT id, person_id FROM taken_accounts
                WHERE login_id = $1 AND subject = $2 AND NOT is_off",
            )
            .bind(login.id.as_uuid())
            .bind(&account.subject)
            .fetch_optional(tx.connection())
            .await?;
            // The same is asked where nobody is known, as in `person_of_account`.
            let (id, person) = found.unwrap_or_default();
            let person = found.map_or_else(nobody, |_| PersonId::from_uuid(person));
            let mut tx = tx.as_person(person).await?;
            let takes = tx.customer_of(login, at).await?.map(|(_, taken)| taken);
            if takes.is_some() {
                sqlx::query(
                    "UPDATE taken_accounts SET last_used_at = $3
                    WHERE person_id = $1 AND id = $2 AND NOT is_off",
                )
                .bind(tx.person())
                .bind(id)
                .bind(now)
                .execute(tx.connection())
                .await?;
            }
            // It can have been taken off since, so it is looked at again together with the number.
            let version: Option<i64> = sqlx::query_scalar(
                "SELECT means_version FROM people WHERE id = $1 AND EXISTS (
                    SELECT FROM taken_accounts WHERE person_id = $1 AND id = $2 AND NOT is_off)",
            )
            .bind(tx.person())
            .bind(id)
            .fetch_optional(tx.connection())
            .await?;
            let known = version.map(|version| KnownAtApp {
                person,
                version: MeansVersion::from_i64(version),
                takes,
            });
            Ok((tx, known))
        })
        .await
    }

    async fn customer_of(
        &self,
        person: PersonId,
        login: OutsideLogin,
        at: AtApp,
    ) -> Result<Option<(String, OutsideLogin)>> {
        self.as_person(person, |mut tx| async move {
            let Some((place, taken)) = tx.customer_of(login, at).await? else {
                return Ok((tx, None));
            };
            let title = sqlx::query_scalar("SELECT title::text FROM organizations WHERE id = $1")
                .bind(place.organization.as_uuid());
            let Called(title) = title.fetch_one(tx.connection()).await?;
            Ok((tx, Some((title, taken))))
        })
        .await
    }

    async fn customer_takes(&self, customer: OrganizationId, login: OutsideLogin) -> Result<bool> {
        self.in_organization(customer, |mut tx| async move {
            let takes = tx.takes_login(login).await?;
            Ok((tx, takes.is_some()))
        })
        .await
    }

    async fn connect_at_customer(
        &self,
        by: &FullySignedIn,
        new: ByAccount<'_>,
        at: AtApp,
        now: OffsetDateTime,
    ) -> Result<Connected> {
        let (person, session) = (by.person(), by.session());
        self.system(System::SignIn, |tx| async move {
            let mut tx = tx.as_person(person).await?;
            hold(person).fetch_optional(tx.connection()).await?;
            let enabled = not_disabled(person).fetch_optional(tx.connection()).await?;
            let open = still_open(person, session);
            let open = open.fetch_optional(tx.connection()).await?;
            if enabled != Some(true) || open != Some(true) {
                return Ok((tx.anywhere(), Connected::SessionOver));
            }
            let Some((place, taken)) = tx.customer_of(new.unknown.login, at).await? else {
                return Ok((tx.anywhere(), Connected::NotAMember));
            };
            // As in `connect_account`: from here on it is used up, whatever comes of it.
            let (tx, is_there) = tx.uses_up(new, now).await?;
            if !is_there {
                return Ok((tx.anywhere(), Connected::Over));
            }
            let mut tx = tx.as_person(person).await?;
            let done = tx.takes_account(place, taken, new, now).await?;
            Ok((tx.anywhere(), done))
        })
        .await
    }
}

impl<S> Tx<S> {
    /// Takes out what waits in the browser, once.
    async fn uses_up(self, new: ByAccount<'_>, now: OffsetDateTime) -> Result<(Tx<System>, bool)> {
        let mut tx = self.enter(System::SignIn).await?;
        let taken = sqlx::query(
            "DELETE FROM outside_begun WHERE id = $1 AND what = 'unknown' AND browser_hash = $2
                AND edition = $3 AND expires_at > $4",
        )
        .bind(new.unknown.id)
        .bind(new.unknown.browser.as_slice())
        .bind(new.unknown.login.edition)
        .bind(now)
        .execute(tx.connection())
        .await?;
        Ok((tx, taken.rows_affected() == 1))
    }
}

impl Tx<InOrganization> {
    async fn open_login(
        &mut self,
        by: &Acting,
        login: OutsideLoginId,
        app: &Ref<AppId>,
        to: ToCustomers<'_>,
    ) -> Result<OutsideLoginSettings> {
        let is = self.outside_login(login).await?;
        let app = self.own_app(app).await?;
        let open = matches!(to, ToCustomers::Open(_));
        if let ToCustomers::Open(tried) = to {
            let not = match KnownServer::from_kind(is.kind.as_str()) {
                None => Some(OutsideLoginFailure::NotForCustomers),
                Some(server) if !tried.contains(&server) => Some(OutsideLoginFailure::KindNotTried),
                Some(_) => (!is.on).then_some(OutsideLoginFailure::IsOff),
            };
            if let Some(not) = not {
                return Err(not.into());
            }
        }
        let sql = if open {
            "INSERT INTO customer_logins (organization_id, login_id, app_id, kind)
            SELECT organization_id, id, $3, kind FROM outside_logins WHERE organization_id = $1 AND id = $2
            ON CONFLICT (login_id, app_id) DO NOTHING"
        } else {
            "DELETE FROM customer_logins WHERE organization_id = $1 AND login_id = $2 AND app_id = $3"
        };
        let done = sqlx::query(sql)
            .bind(self.organization())
            .bind(login.as_uuid())
            .bind(app.id.as_uuid())
            .execute(self.connection())
            .await?;
        if done.rows_affected() > 0 {
            let login = named(&is);
            let event = if open {
                Event::OutsideLoginOpened { login, app }
            } else {
                Event::OutsideLoginClosed { login, app }
            };
            self.record(by.actor(), &event).await?;
        }
        self.outside_login(login).await
    }

    /// The login as this organization takes it, if it is a customer that does.
    async fn takes_login(&mut self, login: OutsideLogin) -> Result<Option<OutsideLogin>> {
        let here = OrganizationId::from_uuid(self.organization());
        let server: Option<String> = sqlx::query_scalar("SELECT taken_login_server($1, $2, $3)")
            .bind(login.id.as_uuid())
            .bind(login.edition)
            .bind(self.organization())
            .fetch_one(self.connection())
            .await?;
        let server = server.as_deref().and_then(KnownServer::from_kind);
        let Some(server) = server else {
            return Ok(None);
        };
        let takes = takes(&self.rules(None).await?.rules);
        Ok(takes.then(|| login.taken(server, here)))
    }

    /// Whether customers that are made for this app now begin with rules that take a login of it.
    pub(crate) async fn opens_a_login_to(&mut self, app: AppId) -> Result<bool> {
        let opens = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM customer_logins c JOIN outside_editions e ON e.login_id = c.login_id
                WHERE c.organization_id = $1 AND c.app_id = $2)",
        )
        .bind(self.organization())
        .bind(app.as_uuid());
        Ok(opens.fetch_one(self.connection()).await?)
    }

    /// Has somebody who belongs here since a moment come by this account from now on, or says why not. Then nothing of
    /// it is to be saved.
    pub(crate) async fn brings_account(
        mut self,
        person: PersonId,
        member: MembershipId,
        new: ByAccount<'_>,
        now: OffsetDateTime,
    ) -> Result<(Self, Option<SignedUp>)> {
        let here = OrganizationId::from_uuid(self.organization());
        let Some(taken) = self.takes_login(new.unknown.login).await? else {
            return Ok((self, Some(SignedUp::AccountOver)));
        };
        let (tx, is_there) = self.uses_up(new, now).await?;
        if !is_there {
            return Ok((tx.in_organization(here).await?, Some(SignedUp::AccountOver)));
        }
        let place = Place {
            organization: here,
            membership: member,
        };
        let mut own = tx.as_person(person).await?;
        let why_not = match own.takes_account(place, taken, new, now).await? {
            Connected::Done => None,
            Connected::SomebodyElses => Some(SignedUp::AccountTaken),
            _ => Some(SignedUp::AccountOver),
        };
        Ok((own.in_organization(here).await?, why_not))
    }
}

fn takes(rules: &Rules) -> bool {
    !rules.are_unread() && rules.methods.contains(&Method::OutsideLoginOfApp)
}

impl Tx<AsPerson> {
    /// See [`CustomerLogins::customer_of`].
    async fn customer_of(
        &mut self,
        login: OutsideLogin,
        at: AtApp,
    ) -> Result<Option<(Place, OutsideLogin)>> {
        let rows = sqlx::query(
            "SELECT m.organization_id, m.id, g.rules, c.kind
            FROM customer_logins c
            JOIN app_organizations o ON o.app_id = c.app_id AND o.made_for_app
            JOIN memberships m ON m.organization_id = o.served_organization_id
                AND m.person_id = $1 AND m.ended_at IS NULL
            JOIN organizations g ON g.id = m.organization_id
            LEFT JOIN last_chosen l ON l.person_id = $1 AND l.app_id = o.app_id AND l.chosen = m.organization_id
            WHERE c.login_id = $2 AND c.app_id = $4 AND ($5::uuid IS NULL OR m.organization_id = $5)
                AND taken_login_server($2, $3, m.organization_id) = c.kind
            ORDER BY l.chosen IS NULL, m.created_at, m.id",
        )
        .bind(self.person())
        .bind(login.id.as_uuid())
        .bind(login.edition)
        .bind(at.app.as_uuid())
        .bind(at.named.map(OrganizationId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        for row in rows {
            let rules: Value = row.try_get("rules")?;
            let server = KnownServer::from_kind(row.try_get("kind")?);
            let Some(server) = server.filter(|_| takes(&Rules::read(&rules))) else {
                continue;
            };
            let organization = OrganizationId::from_uuid(row.try_get("organization_id")?);
            let place = Place {
                organization,
                membership: MembershipId::from_uuid(row.try_get("id")?),
            };
            return Ok(Some((place, login.taken(server, organization))));
        }
        Ok(None)
    }

    /// The account signs them in from now on, at every customer that takes the login. As in `connect`, each statement
    /// looks by itself whether it stands.
    async fn takes_account(
        &mut self,
        place: Place,
        login: OutsideLogin,
        new: ByAccount<'_>,
        now: OffsetDateTime,
    ) -> Result<Connected> {
        const AGAIN: &str =
            "UPDATE taken_accounts SET is_off = false, connected_at = $7, last_used_at = NULL
            WHERE person_id = $1 AND login_id = $3 AND subject = $5 AND $8::uuid IS NOT NULL
                AND taken_login_server($3, $4, $2) = $6";
        // Somebody else's row is not seen here, only that there is one.
        const NEW: &str = "INSERT INTO taken_accounts
                (id, person_id, organization_id, login_id, subject, kind, connected_at)
            SELECT $8, $1, $2, $3, $5, $6, $7 WHERE taken_login_server($3, $4, $2) = $6
            ON CONFLICT ON CONSTRAINT taken_accounts_account_key DO NOTHING";
        let Some(server) = login.taken_from() else {
            return Ok(Connected::Over);
        };
        for sql in [AGAIN, NEW] {
            let done = sqlx::query(sql)
                .bind(self.person())
                .bind(place.organization.as_uuid())
                .bind(login.id.as_uuid())
                .bind(login.edition)
                .bind(&new.account.subject)
                .bind(server.kind())
                .bind(now)
                .bind(Uuid::now_v7())
                .execute(self.connection())
                .await?;
            if done.rows_affected() == 1 {
                let event = Event::OutsideLoginConnected {
                    login: called(login, server),
                    address: new.address.map(str::to_owned),
                    // Customers come only by a server of which Hallkeep knows the address, and none speaks SAML.
                    certificate: None,
                };
                self.record(Some(place), None, &event).await?;
                return Ok(Connected::Done);
            }
        }
        Ok(if self.is_taken(login, server).await? {
            Connected::SomebodyElses
        } else {
            Connected::Over
        })
    }

    async fn is_taken(&mut self, login: OutsideLogin, server: KnownServer) -> Result<bool> {
        let stands =
            sqlx::query_scalar("SELECT coalesce(taken_login_server($1, $2, $3) = $4, false)")
                .bind(login.id.as_uuid())
                .bind(login.edition)
                .bind(login.organization().as_uuid())
                .bind(server.kind());
        Ok(stands.fetch_one(self.connection()).await?)
    }

    /// Those of [`OutsidePeople::own_accounts`](hallkeep_core::OutsidePeople) by which they come in at customers.
    pub(crate) async fn taken_accounts(&mut self) -> Result<Vec<ConnectedAccount>> {
        let rows = sqlx::query(
            "SELECT t.id, t.organization_id, t.login_id, t.kind, t.subject, t.connected_at, t.last_used_at,
                m.id AS membership_id,
                EXISTS (SELECT FROM outside_editions e WHERE e.login_id = t.login_id) AS lets_in
            FROM taken_accounts t JOIN memberships m USING (organization_id, person_id)
            WHERE t.person_id = $1 AND NOT t.is_off ORDER BY t.connected_at, t.id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let places = rows.iter().map(|row| row.try_get("organization_id"));
        let places: BTreeSet<Uuid> = places.collect::<Result<_, _>>()?;
        let title =
            |id: Uuid| format!("SELECT id, title::text FROM organizations WHERE id = '{id}'");
        let mut titles = Vec::new();
        for row in self.of_each_organization(&places, title).await? {
            let Called(title) = row.try_get("title")?;
            titles.push((row.try_get::<Uuid, _>("id")?, title));
        }
        let mut accounts = Vec::new();
        for row in &rows {
            let kind: String = row.try_get("kind")?;
            let Some(server) = KnownServer::from_kind(&kind) else {
                continue;
            };
            let organization: Uuid = row.try_get("organization_id")?;
            let title = titles.iter().find(|(id, _)| *id == organization);
            accounts.push(ConnectedAccount {
                id: row.try_get("id")?,
                organization: OrganizationId::from_uuid(organization),
                membership: MembershipId::from_uuid(row.try_get("membership_id")?),
                login: Named {
                    id: OutsideLoginId::from_uuid(row.try_get("login_id")?),
                    name: server.name().to_owned(),
                },
                // It gets them in elsewhere too, so it is there also when that one has ended.
                place: title.map_or_else(|| server.name().to_owned(), |(_, title)| title.clone()),
                address: None,
                subject: row.try_get("subject")?,
                connected_at: row.try_get("connected_at")?,
                last_used_at: row.try_get("last_used_at")?,
                lets_in: row.try_get("lets_in")?,
            });
        }
        Ok(accounts)
    }
}

/// What the customer reads of it. How whoever set it up calls it is that one's.
pub(crate) fn called(login: OutsideLogin, server: KnownServer) -> Named<OutsideLoginId> {
    Named {
        id: login.id,
        name: server.name().to_owned(),
    }
}

#[cfg(test)]
pub(crate) mod tests;
