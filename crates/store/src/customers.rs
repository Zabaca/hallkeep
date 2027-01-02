//! The customers of an app: how one is made, how somebody signs up to one, and what says that an organization is
//! one (refusal R52). The way back in for the app itself is judged by `core`.

use hallkeep_core::{
    Accepted, AccessId, Acting, ActingForApp, Actor, Agreed, AppId, AppInvitation, AppPeople,
    AppPerson, Approval, Customer, CustomerMaking, CustomerOpening, CustomerRow, CustomerSeen,
    Customers, Entry, Event, Failure, ForCustomer, FullySignedIn, HadBy, Holder, InvitationFailure,
    InvitationId, InvitedInto, InvitedTo, InvitesToApp, KeyId, LETTERS_TO_ONE_IN_A_DAY, Listed,
    MOST_OWN_CUSTOMERS, Made, MembershipId, Mention, Method, Named, NewCustomer, NotAllowed,
    Offered, Once, OrganizationId, Page, Permission, PersonId, Ref, Role, RoleId, Rules, ShownCode,
    SignUpRules, SignedUp, SignsUp, SignsUpTo, Thing, Through, ToSignUp, WhoSignsUp, mailbox,
    waits_for_most,
};
use serde_json::json;
use sqlx::Row;
use sqlx::types::Json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result, Taken};
use crate::invitations::{Brings, Holder as AddressOf, Settles, To, Used, WithApp};
use crate::manage::{id_and_name, listed, mention, missing, rows_of};
use crate::scope::{Anywhere, AsPerson, InOrganization, Maker, System, Tx};
use crate::sign_ups::rules_in;
use crate::tokens::Ended;
use crate::tries::hash_of_address;

/// Of so many customers of an app that somebody has left it is asked whether they had it there, the last first.
const MOST_LEFT: usize = 20;

/// What an address that was shown brings in an organization.
pub(crate) enum ByAddress {
    Nobody,
    /// Somebody signs in with it who belongs somewhere, or who is disabled.
    Known,
    Invited(Used),
    /// Somebody belongs there with it, or did.
    WasThere,
}

/// An app that a customer can have, with what its owner is called.
struct ForApp {
    app: Mention<AppId>,
    owner: OrganizationId,
    owner_title: String,
    /// Of whoever signs up by themselves.
    rules: SignUpRules,
    /// They join by the domain of their address, which this organization has proven and lets people in by.
    by_domain: bool,
}

impl ForApp {
    /// Whether somebody there says yes to whoever signs up. Not to whoever joins by the domain that the
    /// organization lets people in by: that is its yes.
    fn waits_for_a_yes(&self) -> bool {
        !self.by_domain && self.rules.waits_for_a_yes()
    }

    /// Whether whoever comes by themselves does so by the domain of their address: by one that an organization
    /// lets people in by, or into the one for all of an app that takes only certain domains.
    fn goes_by_domains(&self) -> bool {
        self.by_domain || (!self.rules.own && !self.rules.domains.is_empty())
    }
}

impl Customers for Store {
    async fn app_the_key_names(
        &self,
        owner: OrganizationId,
        key: KeyId,
        app: &Ref<AppId>,
    ) -> Result<Option<AppId>> {
        self.in_organization(owner, |mut tx| async move {
            let (id, name) = id_and_name(app, AppId::as_uuid);
            let found: Option<Uuid> = sqlx::query_scalar(
                "SELECT a.id FROM keys k
                JOIN key_apps n ON n.organization_id = $1 AND n.key_id = k.id
                JOIN apps a ON a.organization_id = $1 AND a.id = n.app_id
                WHERE k.organization_id = $1 AND k.id = $2 AND k.only_named_apps
                    AND (a.id = $3 OR a.name = $4)",
            )
            .bind(tx.organization())
            .bind(key.as_uuid())
            .bind(id)
            .bind(name)
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, found.map(AppId::from_uuid)))
        })
        .await
    }

    async fn seen_by_app(&self, by: &ActingForApp) -> Result<CustomerSeen> {
        self.at_one_moment(by.customer(), |mut tx| async move {
            let seen = tx.seen_by_app(by.app()).await?;
            Ok((tx, seen))
        })
        .await
    }

    async fn people_of_app(
        &self,
        by: &ActingForApp,
        page: Page<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<AppPeople> {
        self.at_one_moment(by.customer(), |tx| async move {
            tx.people_of_app(by, &page, now).await
        })
        .await
    }

    async fn invite_to_app(
        &self,
        by: &ActingForApp,
        new: &InvitesToApp,
        now: OffsetDateTime,
    ) -> Result<AppInvitation> {
        let needs = [ForCustomer::InviteMembers, ForCustomer::ChangeAccess];
        self.change_for_app(by, false, &needs, |tx, app| async move {
            tx.invite_to_app(by, app, new, self.letters_a_day, now)
                .await
        })
        .await
    }

    async fn give_app(
        &self,
        by: &ActingForApp,
        to: MembershipId,
        role: Option<&Ref<RoleId>>,
    ) -> Result<AppPerson> {
        let needs = [ForCustomer::ChangeAccess];
        self.change_for_app(by, false, &needs, |tx, app| async move {
            tx.give_app(by, app, to, role).await
        })
        .await
    }

    async fn take_app(&self, by: &ActingForApp, from: MembershipId) -> Result<()> {
        let needs = [ForCustomer::ChangeAccess];
        self.change_for_app(by, true, &needs, |tx, app| async move {
            tx.take_app(app, from).await
        })
        .await
    }

    async fn customer_row(
        &self,
        owner: OrganizationId,
        key: KeyId,
        app: AppId,
        customer: OrganizationId,
    ) -> Result<CustomerRow> {
        self.in_organization(owner, |mut tx| async move {
            let row = sqlx::query(
                "SELECT k.only_named_apps AND EXISTS (
                        SELECT FROM key_apps n
                        WHERE n.organization_id = $1 AND n.key_id = k.id AND n.app_id = $3) AS names_app,
                    o.made_for_app, a.disabled_at
                FROM keys k
                LEFT JOIN (app_organizations o JOIN apps a ON a.organization_id = $1 AND a.id = o.app_id)
                    ON o.organization_id = $1 AND o.app_id = $3 AND o.served_organization_id = $4
                        AND NOT EXISTS (SELECT FROM organization_ends e
                            WHERE e.organization_id = $4 AND e.taken_back_at IS NULL)
                WHERE k.organization_id = $1 AND k.id = $2",
            )
            .bind(tx.organization())
            .bind(key.as_uuid())
            .bind(app.as_uuid())
            .bind(customer.as_uuid())
            .fetch_one(tx.connection())
            .await?;
            let made_for_app: Option<bool> = row.try_get("made_for_app")?;
            let app_disabled_at = row.try_get("disabled_at")?;
            let row = CustomerRow {
                names_app: row.try_get("names_app")?,
                opening: made_for_app.map(|made_for_app| CustomerOpening {
                    made_for_app,
                    app_disabled_at,
                }),
            };
            Ok((tx, row))
        })
        .await
    }

    async fn make_customer(
        &self,
        by: &Acting,
        new: &NewCustomer,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<OrganizationId>> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            if let Some(id) = tx.once(by, once, new.id.as_uuid(), now).await? {
                return Ok((tx, Made::Before(OrganizationId::from_uuid(id))));
            }
            // Its owner would be invited to something that nobody can open.
            let off: Option<bool> = sqlx::query_scalar(
                "SELECT disabled_at IS NOT NULL FROM apps WHERE organization_id = $1 AND id = $2",
            )
            .bind(tx.organization())
            .bind(new.app.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            if off == Some(true) {
                return Err(Failure::CustomerAppOff.into());
            }
            let (tx, _) = tx.makes_customer(by, new, self.letters_a_day, now).await?;
            Ok((tx, Made::Now(new.id)))
        })
        .await
    }

    async fn whose_customer(&self, by: &Acting) -> Result<Option<InvitedTo>> {
        self.read(by, |tx| async move { tx.customer_of_what().await })
            .await
    }

    async fn app_of_customer(&self, by: &Acting) -> Result<Option<AppId>> {
        self.read(by, |mut tx| async move {
            let app = tx.app_of_customer().await?;
            Ok((tx, app))
        })
        .await
    }

    async fn customers(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        their_id: Option<&str>,
        page: Page<OrganizationId>,
    ) -> Result<Listed<Customer>> {
        self.read(by, |mut tx| async move {
            let app = tx.own_app(app).await?.id;
            let found = tx.customers_of(app, None, their_id, &page).await?;
            Ok((tx, found))
        })
        .await
    }

    async fn customer(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        id: OrganizationId,
    ) -> Result<Customer> {
        self.read(by, |mut tx| async move {
            let app = tx.own_app(app).await?.id;
            let found = tx.one_customer(app, id).await?;
            Ok((tx, found))
        })
        .await
    }

    async fn customer_making(&self, by: &Acting, app: &Ref<AppId>) -> Result<CustomerMaking> {
        self.read(by, |mut tx| async move {
            let app = tx.own_app(app).await?;
            let is = tx.customer_making_of(app).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn set_customer_making(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        on: bool,
    ) -> Result<CustomerMaking> {
        if on {
            self.change(by, Permission::ManageApps, |mut tx, _| async move {
                let app = tx.own_app(app).await?;
                if tx.writes_customer_making(app.id, true).await? {
                    let event = Event::CustomerMakingTurnedOn { app: app.clone() };
                    tx.record(by.actor(), &event).await?;
                }
                let is = tx.customer_making_of(app).await?;
                Ok((tx, is))
            })
            .await
        } else {
            self.take_away(by, Permission::ManageApps, |mut tx, _| async move {
                let app = tx.own_app(app).await?;
                if tx.writes_customer_making(app.id, false).await? {
                    let event = Event::CustomerMakingTurnedOff { app: app.clone() };
                    tx.record(by.actor(), &event).await?;
                }
                let is = tx.customer_making_of(app).await?;
                Ok((tx, is, Ended::no_access()))
            })
            .await
        }
    }

    async fn set_their_id(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        id: OrganizationId,
        their_id: Option<&str>,
        in_place_of: Option<&str>,
        said: Option<OrganizationId>,
    ) -> Result<Customer> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.own_app(app).await?;
            let of_app = app.id;
            let was = tx.one_customer(of_app, id).await?;
            if was.their_id.as_deref() == their_id {
                return Ok((tx, was));
            }
            // Asked in the statement itself, so that of two at once the second does not take the first's.
            let changed = sqlx::query(
                "UPDATE app_organizations SET their_id = $4
                WHERE organization_id = $1 AND app_id = $2 AND served_organization_id = $3
                    AND their_id IS NOT DISTINCT FROM $5",
            )
            .bind(tx.organization())
            .bind(of_app.as_uuid())
            .bind(id.as_uuid())
            .bind(their_id)
            .bind(in_place_of)
            .execute(tx.connection())
            .await?;
            if changed.rows_affected() == 0 {
                return Err(Failure::TheirIdIsAnother.into());
            }
            let had_by = match their_id {
                Some(to) => {
                    tx.writes_down_their_id(of_app, to, was.organization.id)
                        .await?
                }
                None => None,
            };
            let mut tx = Box::pin(tx.knows_whose(by, had_by.as_ref(), said)).await?;
            let event = Event::CustomerChanged {
                app,
                customer: was.organization.clone(),
                their_id: their_id.map(str::to_owned),
                was: was.their_id.clone(),
                had_by,
            };
            tx.record(by.actor(), &event).await?;
            let now = tx.one_customer(of_app, id).await?;
            Ok((tx, now))
        })
        .await
    }

    async fn asked_at_sign_up(
        &self,
        by: &FullySignedIn,
        app: AppId,
        to: &SignsUpTo,
        address: &str,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<std::result::Result<ToSignUp, SignedUp>> {
        let person = by.person();
        let asked = match to {
            SignsUpTo::Customer(id) | SignsUpTo::Invited(id) | SignsUpTo::ByDomain(id) => {
                self.in_organization(*id, |tx| async move {
                    let brings = to.brings(app);
                    let (tx, app) = tx.app_to_sign_up_to(to, app).await?;
                    let Some(app) = app else {
                        return Ok((tx.anywhere(), Err(SignedUp::NotOpen)));
                    };
                    let (mut tx, by_owner) = tx.goes_by_owner(&app, person).await?;
                    if by_owner {
                        return Ok((tx.anywhere(), Err(SignedUp::GoesByOwner)));
                    }
                    if let Some(why_not) = tx.stays_out(person).await? {
                        return Ok((tx.anywhere(), Err(why_not)));
                    }
                    let (mut tx, joins) = tx.joins_with(person, Some(by), address).await?;
                    let mut invited = None;
                    // Only of an address that is theirs, or they would learn who was there, or is to come.
                    if joins.is_theirs {
                        if tx.who_left(address).await?.is_some() {
                            return Ok((tx.anywhere(), Err(SignedUp::HasLeft)));
                        }
                        (tx, invited) = tx.invited_at(address, brings, now).await?;
                        if tx.had_before(address, invited.as_ref()).await? {
                            return Ok((tx.anywhere(), Err(SignedUp::HasLeft)));
                        }
                        if invited.is_none() && brings.is_none() {
                            let why_not;
                            (tx, why_not) =
                                tx.keeps_out(&app, person, address, browser, now).await?;
                            if let Some(why_not) = why_not {
                                return Ok((tx.anywhere(), Err(why_not)));
                            }
                        }
                    }
                    if invited.is_none() && brings.is_some() {
                        return Ok((tx.anywhere(), Err(SignedUp::NotOpen)));
                    }
                    let waits = app.waits_for_a_yes() && invited.is_none();
                    let invited = match &invited {
                        Some(used) => Some(tx.invited_there(used).await?),
                        None => None,
                    };
                    Ok((
                        tx.anywhere(),
                        Ok(ToSignUp {
                            joins,
                            invited,
                            waits,
                        }),
                    ))
                })
                .await
            }
            SignsUpTo::New(_) => {
                self.system(System::FindApp, |tx| async move {
                    let (tx, app) = tx.app_for_customers(app).await?;
                    let Some(app) = app else {
                        return Ok((tx, Err(SignedUp::NotOpen)));
                    };
                    let mut tx = tx.in_organization(app.owner).await?;
                    if tx.place_of(person).await?.is_some() {
                        return Ok((tx.anywhere(), Err(SignedUp::GoesByOwner)));
                    }
                    let mut own = tx.as_person(person).await?;
                    let rules = Rules::of_new_customer();
                    let joins = own.joins_by(rules, Some(by), address).await?;
                    // As above: which domains it names, and how many were made with an address, is said only of one
                    // that is theirs.
                    let theirs = joins.is_theirs.then_some(address);
                    let (tx, made_most) = own.made_most(person, theirs, app.app.id).await?;
                    if made_most {
                        return Ok((tx.anywhere(), Err(SignedUp::MadeMost)));
                    }
                    own = tx.as_person(person).await?;
                    if joins.is_theirs {
                        let tx = own.in_organization(app.owner).await?;
                        let (tx, why_not) =
                            tx.keeps_out(&app, person, address, browser, now).await?;
                        if let Some(why_not) = why_not {
                            return Ok((tx.anywhere(), Err(why_not)));
                        }
                        own = tx.as_person(person).await?;
                    }
                    let asked = ToSignUp {
                        joins,
                        invited: None,
                        waits: false,
                    };
                    Ok((own.anywhere(), Ok(asked)))
                })
                .await
            }
        };
        match asked {
            // No other answer than for one that never was.
            Err(Error::Ended) => Ok(Err(SignedUp::NotOpen)),
            asked => asked,
        }
    }

    async fn sign_up(&self, new: &SignsUp<'_>, now: OffsetDateTime) -> Result<SignedUp> {
        let done = match &new.to {
            SignsUpTo::Customer(id) | SignsUpTo::Invited(id) | SignsUpTo::ByDomain(id) => {
                let turn = self.turn_to_sign_up(*id).await?;
                let done = self.change_in(*id, None, |mut tx| async move {
                    // Whoever ends a membership there or closes the app waits, or was before this.
                    tx.hold().await?;
                    let (tx, app) = tx.app_to_sign_up_to(&new.to, new.app).await?;
                    let Some(app) = app else {
                        return Ok((tx.anywhere(), SignedUp::NotOpen));
                    };
                    let (tx, came) = tx.takes_in(new, &app, None, now).await?;
                    let is_in = matches!(came, SignedUp::Joined(_));
                    Ok((if is_in { tx.anywhere() } else { tx.give_up() }, came))
                });
                let done = done.await;
                turn.done();
                done
            }
            SignsUpTo::New(title) => {
                self.system(System::FindApp, |tx| async move {
                    let (tx, app) = tx.app_for_customers(new.app).await?;
                    let Some(app) = app else {
                        return Ok((tx.anywhere(), SignedUp::NotOpen));
                    };
                    let (tx, had_app) = tx.had_app_before(&new.who, &app).await?;
                    let (tx, customer, owner) = tx
                        .new_customer(OrganizationId::new(), &app, title, None)
                        .await?;
                    let (tx, came) = tx.takes_in(new, &app, Some(owner), now).await?;
                    if !matches!(came, SignedUp::Joined(_)) {
                        return Ok((tx.give_up(), came));
                    }
                    let (tx, is_one_more) = tx.notes_who_made_it(&new.who, &app).await?;
                    if !is_one_more {
                        return Ok((tx.give_up(), SignedUp::MadeMost));
                    }
                    let mut tx = tx.in_organization(app.owner).await?;
                    let event = Event::OrganizationMade {
                        organization: customer,
                        for_app: Some(app.app.clone()),
                        had_app,
                        their_id: None,
                        had_by: None,
                    };
                    tx.record(Actor::System, &event).await?;
                    Ok((tx.anywhere(), came))
                })
                .await
            }
        };
        match done {
            // Somebody else has shown at the same moment that it is theirs.
            Err(Error::Taken(Taken::Address)) => Ok(SignedUp::Not(Accepted::IsKnown)),
            // Its organization has ended, or the app is being removed at this moment.
            Err(Error::Ended | Error::Reference) => Ok(SignedUp::NotOpen),
            // They signed out meanwhile, or were disabled.
            Err(Error::NotAllowed(NotAllowed::Permission)) => {
                Ok(SignedUp::Not(Accepted::SignedOut))
            }
            done => done,
        }
    }
}

impl Tx<InOrganization> {
    /// Whose customer the organization is, when it was made as one: the app's title and that of its organization. It
    /// stands when the app is closed to it, and is none once either is removed.
    pub(crate) async fn customer_of_what(mut self) -> Result<(Self, Option<InvitedTo>)> {
        let id = OrganizationId::from_uuid(self.organization());
        let (maker, app): (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
            "SELECT customer_of_organization, customer_of_app FROM organizations WHERE id = $1",
        )
        .bind(id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let Some((maker, app)) = maker.zip(app) else {
            return Ok((self, None));
        };
        let maker = Maker(OrganizationId::from_uuid(maker), AppId::from_uuid(app));
        let mut reading = self.enter(maker).await?;
        let titles: Option<(String, String)> = sqlx::query_as(
            "SELECT a.title::text, o.title::text FROM organizations o, apps a
            WHERE o.id = $1 AND a.id = $2",
        )
        .bind(maker.0.as_uuid())
        .bind(maker.1.as_uuid())
        .fetch_optional(reading.connection())
        .await?;
        let of = titles.map(|(title, owner_title)| InvitedTo { title, owner_title });
        Ok((reading.in_organization(id).await?, of))
    }
}

impl<S> Tx<S> {
    /// Whether they have made as many customers of this app by signing up as one person does, or somebody with this
    /// address has, which has to be shown to be theirs. One that has ended counts until it is removed, or whoever ends
    /// each would make as many as they like.
    async fn made_most(
        self,
        person: PersonId,
        address: Option<&str>,
        app: AppId,
    ) -> Result<(Tx<System>, bool)> {
        let mut tx = self.enter(System::SignIn).await?;
        let made: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM customers_by_sign_up
            WHERE app_id = $1 AND (person_id = $2 OR address_hash = $3)",
        )
        .bind(app.as_uuid())
        .bind(person.as_uuid())
        .bind(address.map(|address| hash_of_address(app, address).to_vec()))
        .fetch_one(tx.connection())
        .await?;
        Ok((tx, made >= MOST_OWN_CUSTOMERS))
    }

    /// Makes an organization with its roles and opens this app to it, as one that was made for the app. The two are
    /// written in one scope, which sees no organization that was there before.
    async fn new_customer(
        self,
        id: OrganizationId,
        app: &ForApp,
        title: &str,
        their_id: Option<&str>,
    ) -> Result<(Tx<InOrganization>, Mention<OrganizationId>, RoleId)> {
        let mut maker = self.in_organization(app.owner).await?;
        let takes_login = maker.opens_a_login_to(app.app.id).await?;
        let mut rules = Rules::of_new_customer();
        if takes_login {
            rules.methods.insert(Method::OutsideLoginOfApp);
        }
        let mut tx = maker.enter(System::NewCustomer).await?;
        let customer = Mention {
            id,
            name: short_name_of(id),
            title: title.to_owned(),
        };
        sqlx::query(
            "INSERT INTO organizations (id, name, title, rules, customer_of_organization, customer_of_app)
            VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(id.as_uuid())
        .bind(&customer.name)
        .bind(&customer.title)
        .bind(Json(rules))
        .bind(app.owner.as_uuid())
        .bind(app.app.id.as_uuid())
        .execute(tx.connection())
        .await?;
        sqlx::query(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id,
                owner_title, served_name, served_title, made_for_app, their_id)
            VALUES ($1, $2, $3, $4, $5, $6, true, $7)",
        )
        .bind(app.owner.as_uuid())
        .bind(app.app.id.as_uuid())
        .bind(id.as_uuid())
        .bind(&app.owner_title)
        .bind(&customer.name)
        .bind(&customer.title)
        .bind(their_id)
        .execute(tx.connection())
        .await?;
        let mut tx = tx.in_organization(id).await?;
        let owner = tx.create_roles().await?;
        let event = Event::OrganizationMade {
            organization: customer.clone(),
            for_app: Some(app.app.clone()),
            had_app: false,
            their_id: None,
            had_by: None,
        };
        tx.record(Actor::System, &event).await?;
        Ok((tx, customer, owner))
    }
}

/// Short names are public and there is one of each. One that somebody chose, or that comes from the title, would tell
/// any stranger which businesses are customers here. The last digits of an id are drawn by chance.
fn short_name_of(id: OrganizationId) -> String {
    let id = id.as_uuid().simple().to_string();
    format!("customer-{}", id.get(20..).unwrap_or(&id))
}

impl Tx<System> {
    /// Only in [`System::SignIn`]. Whether this browser showed the address by digits a moment ago.
    pub(crate) async fn has_shown_lately(
        &mut self,
        address: &str,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<bool> {
        let has_shown = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM email_codes WHERE address_key = lower($1 COLLATE \"C\")
                AND browser_hash = $2 AND used_at IS NOT NULL AND shown_until > $3)",
        )
        .bind(address)
        .bind(browser.as_slice())
        .bind(now)
        .fetch_one(self.connection())
        .await?;
        Ok(has_shown)
    }
}

impl Tx<System> {
    /// Only in [`System::FindApp`]. None when it is off or not there, or when whoever signs up to it makes no
    /// organization of their own. That stays so until this is saved.
    async fn app_for_customers(mut self, app: AppId) -> Result<(Tx<Anywhere>, Option<ForApp>)> {
        let row = sqlx::query(
            "SELECT id, name::text, title::text, organization_id FROM apps
            WHERE id = $1 AND disabled_at IS NULL",
        )
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else {
            return Ok((self.anywhere(), None));
        };
        let owner = OrganizationId::from_uuid(row.try_get("organization_id")?);
        let mut tx = self.in_organization(owner).await?;
        tx.signs_up_to(app).await?;
        let rules = sqlx::query(
            "SELECT domains, waits, own FROM sign_ups
            WHERE organization_id = $1 AND app_id = $2 AND on_since IS NOT NULL AND own",
        )
        .bind(tx.organization())
        .bind(app.as_uuid())
        .fetch_optional(tx.connection())
        .await?;
        let Some(rules) = rules else {
            return Ok((tx.anywhere(), None));
        };
        let app = ForApp {
            app: mention(&row, ["id", "name", "title"], AppId::from_uuid)?,
            owner,
            owner_title: tx.settings(None).await?.organization.title,
            rules: rules_in(&rules)?,
            by_domain: false,
        };
        Ok((tx.anywhere(), Some(app)))
    }
}

/// So many customers of an app are looked into for one address, those first that invited it first.
const MOST_INVITED: usize = 10;

impl Tx<Anywhere> {
    /// The customers of the app where an invitation is open for this address that brings the app, and that would let
    /// them in by it. Only to be told to whoever has shown the address: `person` when they are known.
    pub(crate) async fn invited_to_customers(
        self,
        app: AppId,
        address: &str,
        person: Option<PersonId>,
        now: OffsetDateTime,
    ) -> Result<(Self, Offered)> {
        let mut finding = self.enter(System::FindInvitation).await?;
        let mut ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT organization_id FROM invitations
            WHERE address_key = lower($1 COLLATE \"C\") AND gives_app = $2
                AND used_at IS NULL AND revoked_at IS NULL AND expires_at > $3
            GROUP BY organization_id ORDER BY min(created_at), organization_id LIMIT $4 + 1",
        )
        .bind(address)
        .bind(app.as_uuid())
        .bind(now)
        .bind(MOST_INVITED as i64)
        .fetch_all(finding.connection())
        .await?;
        let mut offered = Offered {
            are_more: ids.len() > MOST_INVITED,
            ..Offered::default()
        };
        ids.truncate(MOST_INVITED);
        let mut tx = finding.anywhere();
        for id in ids {
            let id = OrganizationId::from_uuid(id);
            let to = SignsUpTo::Invited(id);
            let inside = tx.in_organization(id).await?;
            let (mut inside, is_open) = inside.app_to_sign_up_to(&to, app).await?;
            let mut invited = None;
            if is_open.is_some() {
                (inside, invited) = match person {
                    None => match inside.brought_by(address, Some(app), now).await? {
                        (inside, ByAddress::Invited(used)) => (inside, Some(used)),
                        (inside, _) => (inside, None),
                    },
                    Some(person) => {
                        let stays_out = inside.stays_out(person).await?.is_some()
                            || inside.who_left(address).await?.is_some();
                        let found;
                        (inside, found) = inside.invited_at(address, Some(app), now).await?;
                        let is_out =
                            stays_out || inside.had_before(address, found.as_ref()).await?;
                        (inside, found.filter(|_| !is_out))
                    }
                };
            }
            if let Some(used) = invited {
                offered.all.push(InvitedInto {
                    id,
                    title: inside.settings(None).await?.organization.title,
                    there: inside.invited_there(&used).await?,
                });
            }
            tx = inside.anywhere();
        }
        Ok((tx, offered))
    }

    /// Whether whoever signs up had this app at a customer of it that they belong to no more, whether they were ended
    /// there or left. It keeps nobody out: whoever keeps the app is told, since it knows them by the same id as before.
    /// Whoever only belonged there is not known to the app.
    async fn had_app_before(self, who: &WhoSignsUp<'_>, app: &ForApp) -> Result<(Self, bool)> {
        let (tx, person) = match who {
            WhoSignsUp::Known { by, .. } => (self, Some(by.person())),
            WhoSignsUp::New { shown, .. } => {
                let mut signing_in = self.enter(System::SignIn).await?;
                let address: Option<String> = sqlx::query_scalar(
                    "SELECT address::text FROM email_codes WHERE id = $1 AND browser_hash = $2",
                )
                .bind(shown.id)
                .bind(shown.browser.as_slice())
                .fetch_optional(signing_in.connection())
                .await?;
                let finding = signing_in.enter(System::FindPerson).await?;
                let (finding, holder) = match address {
                    Some(address) => finding.holder(&address).await?,
                    None => (finding, AddressOf::Nobody),
                };
                let left = match holder {
                    AddressOf::Left(person) => Some(person),
                    AddressOf::Stays | AddressOf::Nobody => None,
                };
                (finding.anywhere(), left)
            }
        };
        let Some(person) = person else {
            return Ok((tx, false));
        };
        let mut own = tx.as_person(person).await?;
        let left: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
            "SELECT m.organization_id, m.id, EXISTS (SELECT FROM last_chosen l
                    WHERE l.person_id = $1 AND l.app_id = $2 AND l.chosen = m.organization_id)
            FROM memberships m WHERE m.person_id = $1 AND m.ended_at IS NOT NULL
            ORDER BY m.ended_at DESC",
        )
        .bind(own.person())
        .bind(app.app.id.as_uuid())
        .fetch_all(own.connection())
        .await?;
        let mut tx = own.in_organization(app.owner).await?;
        let customers: Vec<Uuid> = sqlx::query_scalar(
            "SELECT o.served_organization_id FROM app_organizations o
            WHERE o.organization_id = $1 AND o.app_id = $2 AND o.made_for_app
                AND o.served_organization_id = ANY($3)",
        )
        .bind(tx.organization())
        .bind(app.app.id.as_uuid())
        .bind(left.iter().map(|one| one.0).collect::<Vec<_>>())
        .fetch_all(tx.connection())
        .await?;
        let of_the_app = left.into_iter().filter(|one| customers.contains(&one.0));
        for (there, member, came_through) in of_the_app.take(MOST_LEFT) {
            if came_through {
                return Ok((tx.anywhere(), true));
            }
            tx = tx.in_organization(OrganizationId::from_uuid(there)).await?;
            // What they had goes when they are ended. The report on it stays for as long as the log is kept, and
            // names each app that they could open then or had opened before.
            let had = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM departures WHERE organization_id = $1 AND membership_id = $2
                    AND report -> 'apps' @> $3)",
            )
            .bind(tx.organization())
            .bind(member)
            .bind(Json(json!([{ "app": { "id": app.app.id } }])))
            .fetch_one(tx.connection())
            .await?;
            if had {
                return Ok((tx.anywhere(), true));
            }
        }
        Ok((tx.anywhere(), false))
    }
}

impl Tx<InOrganization> {
    /// Writes down that the app calls this customer so, after its opening has taken the id. Says who it called so
    /// last, where that was another.
    async fn writes_down_their_id(
        &mut self,
        app: AppId,
        their_id: &str,
        customer: OrganizationId,
    ) -> Result<Option<HadBy>> {
        let organization = self.organization();
        // Of two who give the same one at once, the second waits here for the first.
        let first = sqlx::query(
            "INSERT INTO app_their_ids (organization_id, app_id, their_id, customer_id)
            VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
        )
        .bind(organization)
        .bind(app.as_uuid())
        .bind(their_id)
        .bind(customer.as_uuid())
        .execute(self.connection())
        .await?;
        if first.rows_affected() == 1 {
            return Ok(None);
        }
        let had: Uuid = sqlx::query_scalar(
            "SELECT customer_id FROM app_their_ids
            WHERE organization_id = $1 AND app_id = $2 AND their_id = $3 FOR UPDATE",
        )
        .bind(organization)
        .bind(app.as_uuid())
        .bind(their_id)
        .fetch_one(self.connection())
        .await?;
        if had == customer.as_uuid() {
            return Ok(None);
        }
        sqlx::query(
            "UPDATE app_their_ids SET customer_id = $4
            WHERE organization_id = $1 AND app_id = $2 AND their_id = $3",
        )
        .bind(organization)
        .bind(app.as_uuid())
        .bind(their_id)
        .bind(customer.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(Some(HadBy::new(OrganizationId::from_uuid(had))))
    }

    /// A person who gives a customer an id that another had says whose it was, and is told it once by the refusal.
    /// An agent waits for a person, who reads it.
    async fn knows_whose(
        self,
        by: &Acting,
        had: Option<&HadBy>,
        said: Option<OrganizationId>,
    ) -> Result<Self> {
        let Some(had) = had else {
            return Ok(self);
        };
        if matches!(by.actor(), Actor::Agent(_)) || said == Some(had.customer) {
            return Ok(self);
        }
        let mut had = had.clone();
        self.names_had_by(vec![&mut had]).await?;
        Err(Failure::TheirIdWasAnothers(had).into())
    }

    /// Says what each of these customers is to whoever had the app, or that it is gone for good. A yes told them
    /// what it was called then, and they are not told what it is renamed to (ADR 0002): while it is served that is
    /// on the opening, and after that in this organization's own log. Asked each time that it is shown, and written
    /// down nowhere.
    pub(crate) async fn names_had_by(mut self, had: Vec<&mut HadBy>) -> Result<Self> {
        let home = OrganizationId::from_uuid(self.organization());
        for one in had {
            // Only whether it is there is read of it. The scope reads one organization, and needs no app to.
            let mut reading = self.enter(Maker(one.customer, AppId::new())).await?;
            let there: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT FROM organizations WHERE id = $1)")
                    .bind(one.customer.as_uuid())
                    .fetch_one(reading.connection())
                    .await?;
            self = reading.in_organization(home).await?;
            one.gone = !there;
            if one.gone {
                continue;
            }
            one.title = sqlx::query_scalar(
                "SELECT coalesce(
                    (SELECT served_title::text FROM app_organizations
                    WHERE organization_id = $1 AND served_organization_id = $2
                    ORDER BY created_at DESC LIMIT 1),
                    (SELECT l.details #>> '{organization,title}'
                    FROM audit_log_about a
                    JOIN audit_log l ON l.organization_id = a.organization_id AND l.id = a.entry_id
                    WHERE a.organization_id = $1 AND a.about = $2 AND l.kind = 'organization_made'
                    ORDER BY a.at LIMIT 1))",
            )
            .bind(self.organization())
            .bind(one.customer.as_uuid())
            .fetch_one(self.connection())
            .await?;
        }
        Ok(self)
    }

    /// The same in what the log says.
    pub(crate) async fn names_in_entries(mut self, entries: &mut [Entry]) -> Result<Self> {
        let may = |kind: &str| ["organization_made", "customer_changed"].contains(&kind);
        for entry in entries.iter_mut().filter(|entry| may(&entry.kind)) {
            let Ok(mut details) = serde_json::from_str::<serde_json::Value>(&entry.details) else {
                continue;
            };
            let Some(written) = details.get_mut("had_by") else {
                continue;
            };
            let Ok(mut had) = serde_json::from_value::<HadBy>(written.clone()) else {
                continue;
            };
            self = self.names_had_by(vec![&mut had]).await?;
            if let Ok(had) = serde_json::to_value(had) {
                *written = had;
                entry.details = details.to_string();
            }
        }
        Ok(self)
    }

    /// The same in what waits for a person, or was asked of one.
    pub(crate) async fn names_in_approvals(self, approvals: &mut [Approval]) -> Result<Self> {
        let events = approvals
            .iter_mut()
            .flat_map(|one| one.asked.events.iter_mut());
        let had = events.filter_map(Event::had_by_mut).collect();
        self.names_had_by(had).await
    }

    /// See [`Customers::make_customer`].
    pub(crate) async fn makes_customer(
        self,
        by: &Acting,
        new: &NewCustomer,
        letters_a_day: i64,
        now: OffsetDateTime,
    ) -> Result<(Self, InvitationId)> {
        let mut tx = self;
        let app = tx.own_app(&Ref::Id(new.app)).await?;
        let app = ForApp {
            app,
            owner: by.organization(),
            owner_title: tx.settings(None).await?.organization.title,
            rules: SignUpRules::default(),
            by_domain: false,
        };
        if new.link.letter.is_some() {
            tx.may_write_to_more_customers(letters_a_day, now).await?;
            tx = tx.may_write_to_an_owner(now).await?;
            if let Some(mark) = &new.owner_mark {
                tx.writes_to_for_a_customer(mark, now).await?;
            }
        }
        let counts_for = tx.counts_for().await?;
        // What is done over there is not done to this organization: nobody becomes an owner here. That the app
        // is opened to them is, and for that an agent waits for a person's word.
        let (word, watched) = (
            std::mem::take(&mut tx.word),
            std::mem::take(&mut tx.watched),
        );
        let (mut there, customer, _) = tx
            .new_customer(new.id, &app, &new.title, new.their_id.as_deref())
            .await?;
        let to = To {
            address: &new.owner,
            name: None,
            role: Role::Owner,
            groups: &[],
            with_app: Some(WithApp {
                app: app.app.id,
                role: None,
            }),
            by_app: None,
        };
        let invitation = InvitationId::new();
        // Nobody there has invited them, and it stands by itself. Of its letters none is counted yet.
        let maker = (Actor::System, Through::Machine);
        there = there
            .make_invitation(invitation, maker, &to, &new.link, letters_a_day, now)
            .await?;
        // After its first letter, which is one of this organization's.
        if let Some(counts) = counts_for {
            there.counts_from_now_on(counts.app, None).await?;
        }
        let mut tx = there.in_organization(app.owner).await?;
        (tx.word, tx.watched) = (word, watched);
        let had_by = match &new.their_id {
            Some(id) => tx.writes_down_their_id(app.app.id, id, customer.id).await?,
            None => None,
        };
        let mut tx = Box::pin(tx.knows_whose(by, had_by.as_ref(), new.had_by)).await?;
        let event = Event::OrganizationMade {
            organization: customer,
            for_app: Some(app.app.clone()),
            had_app: false,
            their_id: new.their_id.clone(),
            had_by,
        };
        tx.record(by.actor(), &event).await?;
        // Whoever is asked is told who gets in there, and says yes to them alone.
        let owner = Event::InvitationMade {
            invitation,
            address: new.owner.clone(),
            role: Role::Owner,
            groups: Vec::new(),
            app: Some(app.app.clone()),
            app_role: None,
            by_hand: new.link.letter.is_none(),
            handed: new.link.handed,
            by_app: None,
        };
        if new.link.handed {
            // This much of it is the maker's own: whoever has the link gets in there as the owner.
            tx.watched.saw(&owner);
        } else {
            tx.watched.saw_elsewhere(&[(new.id, owner)], true);
        }
        Ok((tx, invitation))
    }

    async fn customer_making_of(&mut self, app: Mention<AppId>) -> Result<CustomerMaking> {
        let on = sqlx::query_scalar(
            "SELECT makes_customers FROM apps WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(app.id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        Ok(CustomerMaking { app, on })
    }

    /// Whether that changed anything.
    async fn writes_customer_making(&mut self, app: AppId, on: bool) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE apps SET makes_customers = $3
            WHERE organization_id = $1 AND id = $2 AND makes_customers <> $3",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(on)
        .execute(self.connection())
        .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Each customer counts its own letters and begins at none. So whoever makes one after the other would write to
    /// as many people as they like, through the mail server of the installation. Those that signed up by themselves
    /// do not count. The invitations that the app's keys send at its customers do.
    pub(crate) async fn may_write_to_more_customers(
        &mut self,
        letters_a_day: i64,
        now: OffsetDateTime,
    ) -> Result<()> {
        if self.customers_made(now).await? >= letters_a_day {
            return Err(InvitationFailure::TooManyLetters(letters_a_day).into());
        }
        Ok(())
    }

    /// How many customers were made here within a day, each of which is one letter or a link in its place.
    pub(crate) async fn customers_made(&mut self, now: OffsetDateTime) -> Result<i64> {
        let made = sqlx::query_scalar(
            "SELECT count(*) FROM audit_log WHERE organization_id = $1
                AND kind IN ('organization_made', 'customer_invited') AND actor <> 'system' AND at > $2",
        )
        .bind(self.organization())
        .bind(now - Duration::DAY)
        .fetch_one(self.connection())
        .await?;
        Ok(made)
    }

    /// Each customer counts what it writes to one address and begins at none. So the organization of the app counts
    /// what goes there about any of them: to the owner of a new one, or to whoever a key of the app invites.
    pub(crate) async fn writes_to_for_a_customer(
        &mut self,
        mark: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<()> {
        // One at a time, or many at once would each find room.
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('customer letters of ' || $1::uuid::text, 0))",
        )
        .bind(self.organization())
        .execute(self.connection())
        .await?;
        let sent: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM customer_letters WHERE organization_id = $1
                AND address_mark = $2 AND at > $3",
        )
        .bind(self.organization())
        .bind(&mark[..])
        .bind(now - Duration::DAY)
        .fetch_one(self.connection())
        .await?;
        if sent >= LETTERS_TO_ONE_IN_A_DAY {
            return Err(InvitationFailure::TooManyLettersToOneForApps.into());
        }
        sqlx::query(
            "INSERT INTO customer_letters (organization_id, address_mark, at) VALUES ($1, $2, $3)",
        )
        .bind(self.organization())
        .bind(&mark[..])
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The customers of an app of this organization, in the order of their ids: all, or the one with this id,
    /// or with this id of the app's own.
    async fn customers_of(
        &mut self,
        app: AppId,
        id: Option<OrganizationId>,
        their_id: Option<&str>,
        page: &Page<OrganizationId>,
    ) -> Result<Listed<Customer>> {
        let rows = sqlx::query(
            "SELECT served_organization_id AS id, served_name::text AS name, served_title::text AS title,
                their_id, created_at AS since
            FROM app_organizations
            WHERE organization_id = $1 AND app_id = $2 AND made_for_app
                AND ($3::uuid IS NULL OR served_organization_id = $3)
                AND ($4::text IS NULL OR their_id = $4)
                AND ($5::uuid IS NULL OR served_organization_id > $5)
            ORDER BY served_organization_id LIMIT $6",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id.map(OrganizationId::as_uuid))
        .bind(their_id)
        .bind(page.after.map(OrganizationId::as_uuid))
        .bind(rows_of(page))
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, |row| {
            Ok(Customer {
                organization: mention(row, ["id", "name", "title"], OrganizationId::from_uuid)?,
                their_id: row.try_get("their_id")?,
                since: row.try_get("since")?,
            })
        })
    }

    async fn one_customer(&mut self, app: AppId, id: OrganizationId) -> Result<Customer> {
        let page = Page {
            after: None,
            limit: 1,
        };
        let found = self.customers_of(app, Some(id), None, &page).await?;
        let customer = found.items.into_iter().next();
        customer.ok_or_else(|| missing(Thing::Customer))
    }

    /// The app, when whoever signs up gets into this organization like this.
    async fn app_to_sign_up_to(
        mut self,
        to: &SignsUpTo,
        app: AppId,
    ) -> Result<(Self, Option<ForApp>)> {
        if matches!(to, SignsUpTo::ByDomain(_)) {
            let (tx, found) = self.app_by_domain(app).await?;
            if found.is_some() {
                return Ok((tx, found));
            }
            // Where each makes their own, a customer of the app takes them by its domain as well.
            let (tx, found) = tx.app_of_a_customer(app).await?;
            let by_domain = |app| ForApp {
                by_domain: true,
                ..app
            };
            return Ok((tx, found.map(by_domain)));
        }
        if to.brings(app).is_none() {
            let app = self.app_that_takes_people(app).await?;
            return Ok((self, app));
        }
        self.app_of_a_customer(app).await
    }

    /// The app, when each who signs up to it makes their own, and this organization is a customer of it.
    async fn app_of_a_customer(mut self, app: AppId) -> Result<(Self, Option<ForApp>)> {
        let here = OrganizationId::from_uuid(self.organization());
        let is_customer: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM app_organizations
                WHERE served_organization_id = $1 AND app_id = $2 AND made_for_app)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if !is_customer {
            return Ok((self, None));
        }
        let finding = self.enter(System::FindApp).await?;
        let (tx, app) = finding.app_for_customers(app).await?;
        Ok((tx.in_organization(here).await?, app))
    }

    /// The app, when it takes whoever signs up into this organization, which was made for it and has kept it open,
    /// and when it is on.
    async fn app_that_takes_people(&mut self, app: AppId) -> Result<Option<ForApp>> {
        let row = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text, o.organization_id, o.owner_title::text,
                s.domains, s.waits, s.own
            FROM app_organizations o JOIN apps a ON a.id = o.app_id
            JOIN sign_ups s ON s.app_id = o.app_id AND s.into_organization_id = $1
                AND s.on_since IS NOT NULL AND NOT s.own
            WHERE o.served_organization_id = $1 AND o.app_id = $2 AND o.made_for_app
                AND a.disabled_at IS NULL",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some(ForApp {
            app: mention(&row, ["id", "name", "title"], AppId::from_uuid)?,
            owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
            owner_title: row.try_get("owner_title")?,
            rules: rules_in(&row)?,
            by_domain: false,
        }))
    }

    /// The app, when whoever has an address at the domain of this organization joins it, which is a customer of
    /// the app.
    async fn app_by_domain(mut self, app: AppId) -> Result<(Self, Option<ForApp>)> {
        let here = OrganizationId::from_uuid(self.organization());
        // What the app says of who signs up stays so until this is saved.
        self.signs_up_to(app).await?;
        // Its settings are its owner's, and name another organization than this one.
        let mut finding = self.enter(System::FindApp).await?;
        let row = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text, o.organization_id, o.owner_title::text,
                s.domains, s.waits, s.own
            FROM app_organizations o JOIN apps a ON a.id = o.app_id AND a.disabled_at IS NULL
            JOIN sign_ups s ON s.app_id = o.app_id AND s.on_since IS NOT NULL AND NOT s.own
            JOIN app_organizations i ON i.app_id = s.app_id
                AND i.served_organization_id = s.into_organization_id AND i.made_for_app
            WHERE o.served_organization_id = $1 AND o.app_id = $2 AND o.made_for_app
                AND NOT EXISTS (SELECT FROM organization_ends e
                    WHERE e.organization_id = s.into_organization_id AND e.taken_back_at IS NULL)",
        )
        .bind(here.as_uuid())
        .bind(app.as_uuid())
        .fetch_optional(finding.connection())
        .await?;
        let tx = finding.in_organization(here).await?;
        let Some(row) = row else {
            return Ok((tx, None));
        };
        let found = ForApp {
            app: mention(&row, ["id", "name", "title"], AppId::from_uuid)?,
            owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
            owner_title: row.try_get("owner_title")?,
            rules: rules_in(&row)?,
            by_domain: true,
        };
        Ok((tx, Some(found)))
    }

    /// See [`SignedUp::GoesByOwner`].
    async fn goes_by_owner(self, app: &ForApp, person: PersonId) -> Result<(Self, bool)> {
        let here = OrganizationId::from_uuid(self.organization());
        let mut owner = self.in_organization(app.owner).await?;
        let is = owner.place_of(person).await?.is_some();
        Ok((owner.in_organization(here).await?, is))
    }

    /// What the app says of somebody known who has an address of theirs and no invitation, when it keeps them out.
    /// Which domains it names is said to nobody who has not just read a letter there.
    async fn keeps_out(
        self,
        app: &ForApp,
        person: PersonId,
        address: &str,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<(Self, Option<SignedUp>)> {
        let here = OrganizationId::from_uuid(self.organization());
        let mut tx = self;
        // By a domain, whoever had the address once and has left it since would else still join.
        if !app.rules.domains.is_empty() || app.by_domain {
            let mut signing_in = tx.enter(System::SignIn).await?;
            let has_shown = signing_in.has_shown_lately(address, browser, now).await?;
            tx = signing_in.in_organization(here).await?;
            if !has_shown {
                return Ok((tx, Some(SignedUp::ShowAgain)));
            }
            if !app.rules.takes(address) {
                return Ok((tx, Some(SignedUp::WrongDomain)));
            }
        }
        if app.goes_by_domains() && tx.ended_with_the_mailbox(address).await? {
            return Ok((tx, Some(SignedUp::HasLeft)));
        }
        if app.by_domain && !tx.lets_join(address, now).await? {
            return Ok((tx, Some(SignedUp::NotOpen)));
        }
        if app.waits_for_a_yes() {
            let mut own = tx.as_person(person).await?;
            let mut all = own.asked_for().await?;
            tx = own.in_organization(here).await?;
            // That one gives way to the new one.
            all.retain(|one| (one.app, one.named) != (app.app.id, Some(here)));
            if waits_for_most(&all, now) {
                return Ok((tx, Some(SignedUp::WaitsForMost)));
            }
        }
        Ok((tx, None))
    }

    /// Whoever belongs here gains nothing by signing up, nor does whoever did once: they were ended, or left, and
    /// this is no way around that.
    async fn stays_out(&mut self, person: PersonId) -> Result<Option<SignedUp>> {
        Ok(match self.place_of(person).await? {
            Some((_, None)) => Some(SignedUp::Not(Accepted::MemberAlready)),
            Some((_, Some(_))) => Some(SignedUp::HasLeft),
            None => None,
        })
    }

    /// Whether somebody was ended here, or left, with an address, the last one or one from before (R58), that leads
    /// to the mailbox that this one does. Where the domain is what lets somebody in, nobody is asked, so what stands
    /// behind a `+` makes nobody else of them.
    pub(crate) async fn ended_with_the_mailbox(&mut self, address: &str) -> Result<bool> {
        let there: Vec<String> = sqlx::query_scalar(
            "SELECT had.address FROM memberships m
            CROSS JOIN LATERAL unnest(m.earlier_addresses || m.address_key) AS had (address)
            WHERE m.organization_id = $1 AND m.ended_at IS NOT NULL
                AND split_part(had.address, '@', 2) = lower(split_part($2, '@', 2) COLLATE \"C\")",
        )
        .bind(self.organization())
        .bind(address)
        .fetch_all(self.connection())
        .await?;
        let theirs = mailbox(address);
        Ok(there.iter().any(|one| mailbox(one) == theirs))
    }

    /// What an address brings here that somebody new has shown to be theirs. Only they may be told.
    ///
    /// An invitation that is open for it counts, and is taken by signing up: so there is no moment in which the
    /// first owner of a customer becomes a plain member of it. Not one that does not bring back whoever left with
    /// the address, or with another one while this was theirs as well ([`Used::brings_back`]).
    pub(crate) async fn brought_by(
        mut self,
        address: &str,
        brings: Option<AppId>,
        now: OffsetDateTime,
    ) -> Result<(Self, ByAddress)> {
        let here = OrganizationId::from_uuid(self.organization());
        let (is_here, mut left) = self.had_here(address).await?;
        let finding = self.enter(System::FindPerson).await?;
        let (finding, holder) = finding.holder(address).await?;
        let mut tx = finding.in_organization(here).await?;
        match holder {
            AddressOf::Stays => return Ok((tx, ByAddress::Known)),
            // Whoever joined by a link that was given by hand has not shown it.
            _ if is_here => return Ok((tx, ByAddress::WasThere)),
            AddressOf::Left(person) => {
                if let Some((_, ended)) = tx.place_of(person).await? {
                    left = left.max(ended);
                }
            }
            AddressOf::Nobody => {}
        }
        let (tx, invitation) = tx.invited_at(address, brings, now).await?;
        let brought = match (invitation, left) {
            (Some(used), left) if left.is_none_or(|left| used.brings_back(left)) => {
                ByAddress::Invited(used)
            }
            (_, Some(_)) => ByAddress::WasThere,
            (_, None) => ByAddress::Nobody,
        };
        Ok((tx, brought))
    }

    /// Takes the digits that somebody new has typed, once, and gives the address that they came from. What is not
    /// saved in the end leaves them as they were.
    async fn takes_shown(
        self,
        shown: ShownCode,
        app: AppId,
        now: OffsetDateTime,
    ) -> Result<(Self, Option<String>)> {
        let here = OrganizationId::from_uuid(self.organization());
        let mut tx = self.enter(System::SignIn).await?;
        let address = sqlx::query_scalar(
            "UPDATE email_codes SET used_at = $4
            WHERE id = $1 AND browser_hash = $2 AND purpose = 'sign_up' AND app_id = $3
                AND used_at IS NULL AND shown_until > $4
            RETURNING address::text",
        )
        .bind(shown.id)
        .bind(shown.browser.as_slice())
        .bind(app.as_uuid())
        .bind(now)
        .fetch_optional(tx.connection())
        .await?;
        Ok((tx.in_organization(here).await?, address))
    }

    /// Has whoever signs up belong here, and gives them access to the app. With the role `owner` they are the first
    /// one here, and otherwise what an invitation says or a plain member.
    async fn takes_in(
        mut self,
        new: &SignsUp<'_>,
        app: &ForApp,
        owner: Option<RoleId>,
        now: OffsetDateTime,
    ) -> Result<(Self, SignedUp)> {
        let here = OrganizationId::from_uuid(self.organization());
        let brings = new.to.brings(new.app);
        let mut invited = None;
        let mut address_shown = String::new();
        let (mut tx, member) = match &new.who {
            WhoSignsUp::New {
                person,
                means,
                shown,
                account,
            } => {
                let (tx, address) = self.takes_shown(*shown, new.app, now).await?;
                let Some(address) = address else {
                    return Ok((tx, SignedUp::NotShown));
                };
                let (mut tx, brought) = tx.brought_by(&address, brings, now).await?;
                match brought {
                    ByAddress::Known => return Ok((tx, SignedUp::Not(Accepted::IsKnown))),
                    ByAddress::WasThere => return Ok((tx, SignedUp::HasLeft)),
                    ByAddress::Invited(used) => invited = Some(used),
                    ByAddress::Nobody if brings.is_some() => return Ok((tx, SignedUp::NotOpen)),
                    ByAddress::Nobody if !app.rules.takes(&address) => {
                        return Ok((tx, SignedUp::WrongDomain));
                    }
                    ByAddress::Nobody => {
                        if app.goes_by_domains() && tx.ended_with_the_mailbox(&address).await? {
                            return Ok((tx, SignedUp::HasLeft));
                        }
                        if app.by_domain && !tx.lets_join(&address, now).await? {
                            return Ok((tx, SignedUp::NotOpen));
                        }
                    }
                }
                address_shown.clone_from(&address);
                let brings = Brings {
                    person: *person,
                    name: &new.name,
                    parts: &new.parts,
                    means: means.as_ref(),
                    address: &address,
                    has_shown_address: true,
                };
                let (tx, member) = tx.new_person(&brings, now).await?;
                let Some(member) = member else {
                    return Ok((tx, SignedUp::Not(Accepted::IsKnown)));
                };
                match account {
                    None => (tx, member),
                    Some(account) => {
                        let (tx, why_not) =
                            tx.brings_account(*person, member.id, *account, now).await?;
                        if let Some(why_not) = why_not {
                            return Ok((tx, why_not));
                        }
                        (tx, member)
                    }
                }
            }
            WhoSignsUp::Known {
                by,
                address,
                browser,
                keeps,
                passkey,
            } => {
                let person = by.person();
                // Looked at when this is saved: whoever ends the session after that ends one of a member.
                self.is_by(person, Some(by.session()));
                let (mut tx, by_owner) = self.goes_by_owner(app, person).await?;
                if by_owner {
                    return Ok((tx, SignedUp::GoesByOwner));
                }
                if let Some(why_not) = tx.stays_out(person).await? {
                    return Ok((tx, why_not));
                }
                let settles = Settles {
                    by,
                    keeps,
                    passkey: *passkey,
                };
                let (mut own, why_not) = tx.settle(&settles, address, now).await?;
                if let Some(why_not) = why_not {
                    return Ok((own.in_organization(here).await?, SignedUp::Not(why_not)));
                }
                if !own.counts_as_theirs(address).await? {
                    return Ok((own.in_organization(here).await?, SignedUp::NotTheirAddress));
                }
                // Whoever belonged nowhere any more and signed up elsewhere is somebody new since then.
                let mut inside = own.in_organization(here).await?;
                if inside.who_left(address).await?.is_some() {
                    return Ok((inside, SignedUp::HasLeft));
                }
                (inside, invited) = inside.invited_at(address, brings, now).await?;
                if inside.had_before(address, invited.as_ref()).await? {
                    return Ok((inside, SignedUp::HasLeft));
                }
                if invited.is_none() && brings.is_some() {
                    return Ok((inside, SignedUp::NotOpen));
                }
                if invited.is_none() {
                    let why_not;
                    (inside, why_not) = inside
                        .keeps_out(app, person, address, *browser, now)
                        .await?;
                    if let Some(why_not) = why_not {
                        return Ok((inside, why_not));
                    }
                }
                address_shown = (*address).to_owned();
                let mut joining = inside.joining(here, person).await?;
                let id = joining.join_as(&new.name, address, true).await?;
                joining.set_name_parts(id, &new.parts).await?;
                let name = new.name.clone();
                (joining.in_organization(here).await?, Named { id, name })
            }
        };
        if let Some(owner) = owner {
            tx.make_first_owner(Actor::System, member.clone(), owner)
                .await?;
        }
        let brought = match &invited {
            Some(used) => tx.use_up(used, member.clone(), now).await?,
            None => None,
        };
        let person = match &new.who {
            WhoSignsUp::New { person, .. } => *person,
            WhoSignsUp::Known { by, .. } => by.person(),
        };
        if app.waits_for_a_yes() && invited.is_none() {
            tx = tx.has_to_wait(member.id, person, &app.app, now).await?;
        } else if brought != Some(app.app.id) {
            // An invitation that brings this app has given it, with its role, and they have it once.
            let to = Holder::Person(member.id);
            tx.create_grant(AccessId::new(), app.app.id, &to, None)
                .await?;
            let given = Event::AccessGiven {
                app: app.app.clone(),
                to: Holder::Person(member.clone()),
                role: None,
                by_app: None,
            };
            tx.record(Actor::System, &given).await?;
        }
        let actor = Actor::Person(member.id);
        let domain = (app.by_domain && invited.is_none())
            .then(|| hallkeep_core::domain_of(&address_shown))
            .flatten();
        let event = Event::SignedUp {
            member,
            app: app.app.clone(),
            domain: domain.map(|domain| domain.to_string()),
        };
        tx.record(actor, &event).await?;
        if let Some(agreed) = &new.agreed {
            // The terms are the app's organization's, so it is written down there.
            let owners = tx.in_organization(app.owner).await?;
            let owners = owners.notes_what_was_agreed(app.app.id, person, agreed, now);
            tx = owners.await?.in_organization(here).await?;
        }
        Ok((tx, SignedUp::Joined(here)))
    }

    async fn notes_what_was_agreed(
        mut self,
        app: AppId,
        person: PersonId,
        agreed: &Agreed,
        now: OffsetDateTime,
    ) -> Result<Self> {
        sqlx::query(
            "INSERT INTO agreements (organization_id, app_id, person_id, agreed_at, terms_address, privacy_address)
            VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(person.as_uuid())
        .bind(now)
        .bind(&agreed.terms)
        .bind(&agreed.privacy)
        .execute(self.connection())
        .await?;
        Ok(self)
    }

    /// Nobody here has heard of them, so until somebody has let them into an app, whatever would open one to them waits
    /// for a person's yes.
    pub(crate) async fn came_by_themselves(&mut self, member: MembershipId) -> Result<()> {
        sqlx::query(
            "UPDATE memberships SET is_stranger = true WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Writes down that whoever signed up has made this one for the app, unless they have made as many as anybody
    /// can. They are held since they joined, so of two at once the second sees the first. Whoever comes as somebody new
    /// has the address alone, which no two have at once.
    async fn notes_who_made_it(
        mut self,
        who: &WhoSignsUp<'_>,
        app: &ForApp,
    ) -> Result<(Tx<Anywhere>, bool)> {
        let here = OrganizationId::from_uuid(self.organization());
        let person = match who {
            WhoSignsUp::New { person, .. } => *person,
            WhoSignsUp::Known { by, .. } => by.person(),
        };
        let address = "SELECT address::text FROM memberships WHERE organization_id = $1";
        let address = sqlx::query_scalar(address).bind(self.organization());
        let address: String = address.fetch_one(self.connection()).await?;
        let (tx, made_most) = self.made_most(person, Some(&address), app.app.id).await?;
        if made_most {
            return Ok((tx.anywhere(), false));
        }
        let mut owner = tx.in_organization(app.owner).await?;
        let counts_for = owner.counts_for().await?;
        let counts_for = counts_for.map_or(app.app.id.as_uuid(), |counts| counts.app);
        let mut tx = owner.in_organization(here).await?;
        let by = (app.app.id, person, address.as_str());
        tx.counts_from_now_on(counts_for, Some(by)).await?;
        Ok((tx.anywhere(), true))
    }

    /// From here on the letters of this organization are counted with those of all customers of this app that came of
    /// somebody who signed up. With the app, the person and the address where it is one of these itself.
    async fn counts_from_now_on(
        &mut self,
        counts_for: Uuid,
        by: Option<(AppId, PersonId, &str)>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO customers_by_sign_up (organization_id, counts_for, app_id, person_id, address_hash)
            VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(self.organization())
        .bind(counts_for)
        .bind(by.map(|(app, ..)| app.as_uuid()))
        .bind(by.map(|(_, person, _)| person.as_uuid()))
        .bind(by.map(|(app, _, address)| hash_of_address(app, address).to_vec()))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// They belong here now, and ask for the app as if they had pressed the button on its page (ticket 25b). It takes
    /// the place of one that they asked for here before they did, which has reached nobody.
    async fn has_to_wait(
        mut self,
        member: MembershipId,
        person: PersonId,
        app: &Mention<AppId>,
        now: OffsetDateTime,
    ) -> Result<Self> {
        let here = OrganizationId::from_uuid(self.organization());
        self.came_by_themselves(member).await?;
        let mut own = self.as_person(person).await?;
        own.note_asking(app.id, &app.title, None, Some(here), now)
            .await?;
        own.in_organization(here).await
    }
}

impl Tx<AsPerson> {
    pub(crate) async fn counts_as_theirs(&mut self, address: &str) -> Result<bool> {
        let counts = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM person_emails WHERE person_id = $1 AND verified_at IS NOT NULL
                AND address_key = lower($2 COLLATE \"C\"))",
        )
        .bind(self.person())
        .bind(address)
        .fetch_one(self.connection())
        .await?;
        Ok(counts)
    }
}

#[cfg(test)]
fn rand_hash() -> String {
    let one = uuid::Uuid::now_v7().as_simple().to_string();
    let other = uuid::Uuid::now_v7().as_simple().to_string();
    // The end of each is drawn by chance.
    format!("{}{other}", one.chars().rev().collect::<String>())
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, side, other) = (walk.store, walk.side, &walk.fixture.b);
    let now = OffsetDateTime::now_utc();
    let new = tests::customer(side.app, 70);
    let done = store.make_customer(walk.by, &new, None, now).await;
    let stands_no_more = matches!(done, Err(Error::NotAllowed(_)));
    walk.did("make_customer", done).await;
    let app = Ref::Id(side.app);
    let done = store.set_their_id(walk.by, &app, new.id, Some("shop-70"), None, None);
    walk.did("set_their_id", done.await).await;
    for (on, name) in [
        (true, "set_customer_making on"),
        (false, "set_customer_making off"),
    ] {
        let done = store.set_customer_making(walk.by, &app, on).await;
        walk.did(name, done.map(drop)).await;
    }

    // Somebody who belongs to neither signs up to an app of the other one, which this one was made for.
    let elsewhere = uuid::Uuid::from_u128(41);
    let (person, session_id) = (
        PersonId::from_uuid(elsewhere),
        hallkeep_core::SessionId::from_uuid(elsewhere),
    );
    let session =
        |ended: &str| format!("UPDATE sessions SET revoked_at = {ended} WHERE id = '{elsewhere}'");
    let made_for = format!(
        "SET session_replication_role = replica;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title,
            made_for_app)
        VALUES ('{0}', '{1}', '{2}', 'B', true) ON CONFLICT DO NOTHING;
        INSERT INTO sign_ups (organization_id, app_id, into_organization_id, on_since)
        VALUES ('{0}', '{1}', '{2}', now()) ON CONFLICT (organization_id, app_id) DO UPDATE
            SET into_organization_id = excluded.into_organization_id, on_since = now();
        INSERT INTO people (id, name) VALUES ('{3}', 'elsewhere') ON CONFLICT DO NOTHING;
        INSERT INTO person_emails (id, person_id, address, verified_at)
        VALUES ('{3}', '{3}', 'elsewhere@example.com', now()) ON CONFLICT DO NOTHING;
        INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name)
        VALUES ('{3}', '{3}', 'login.example.com', decode(repeat('41', 32), 'hex'), '{{}}', 'laptop')
            ON CONFLICT DO NOTHING;
        INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
        VALUES ('{3}', '{3}', decode(repeat('41', 32), 'hex'), now() + interval '1 day') ON CONFLICT DO NOTHING;
        INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
        VALUES ('{3}', '{3}', '{3}', 'passkey', now()) ON CONFLICT DO NOTHING; {4}",
        other.organization,
        other.app,
        side.organization,
        elsewhere,
        session("NULL")
    );
    walk.prepare(made_for).await;
    let full = tests::full(store, person, session_id).await;
    if stands_no_more {
        let ended = session("now()");
        let quietly = format!("SET session_replication_role = replica; {ended}");
        walk.prepare(quietly).await;
    }
    let to = SignsUpTo::Customer(side.organization);
    let done = tests::known(store, other.app, &to, &full, "elsewhere@example.com").await;
    let done = match done {
        Ok(SignedUp::Joined(_)) => Ok(()),
        Ok(SignedUp::Not(Accepted::SignedOut)) => Err(Error::NotAllowed(NotAllowed::Permission)),
        Ok(other) => panic!("{other:?}"),
        Err(error) => Err(error),
    };
    walk.did("sign_up", done).await;
    at_customer(walk, stands_no_more).await;
}

/// What an app's own key does at a customer of it (ticket 42). The customer is the organization that the walk
/// is about, so that its line is the one that fills, and the app is the other one's. The key is good when `core`
/// lets it in, and where whoever makes the other changes stands no more, it has ended by the time of each change.
#[cfg(test)]
async fn at_customer(walk: &mut crate::changes::Walk<'_>, ended: bool) {
    let (store, side, maker) = (walk.store, walk.side, &walk.fixture.b);
    let now = OffsetDateTime::now_utc();
    let (agent, key) = (hallkeep_core::AgentId::new(), KeyId::new());
    // By hand, since no change can be made where the line is full. A new one each time: whoever walks a second
    // time finds the first one's still there.
    let hash = rand_hash();
    let sql = format!(
        "SET session_replication_role = replica;
        INSERT INTO agents (id, organization_id, name, role_id)
        VALUES ('{agent}', '{org}', 'walked-{short}', '{admin}');
        INSERT INTO keys (id, organization_id, agent_id, hash, expires_at, only_named_apps)
        VALUES ('{key}', '{org}', '{agent}', decode('{hash}', 'hex'), now() + interval '1 day', true);
        INSERT INTO key_apps (organization_id, key_id, app_id) VALUES ('{org}', '{key}', '{app}');
        UPDATE app_organizations SET served_name = 'walked', served_title = 'Walked'
            WHERE organization_id = '{org}' AND app_id = '{app}' AND served_organization_id = '{customer}';
        DELETE FROM access WHERE organization_id = '{customer}' AND app_id = '{app}';
        INSERT INTO access (organization_id, id, app_id, membership_id)
        VALUES ('{customer}', gen_random_uuid(), '{app}', '{taken}')",
        short = hash.chars().take(12).collect::<String>(),
        org = maker.organization,
        app = maker.app,
        agent = agent.as_uuid(),
        admin = maker.roles.admin.as_uuid(),
        key = key.as_uuid(),
        customer = side.organization,
        taken = side.shared.membership.as_uuid(),
    );
    walk.prepare(sql).await;
    let mut bytes = [0; 32];
    for (byte, two) in bytes.iter_mut().zip(hash.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap();
    }
    let at = hallkeep_core::decide_for_customer(store, bytes, maker.app, side.organization, now);
    let by = at.await.unwrap().unwrap();
    if ended {
        let end = format!(
            "UPDATE keys SET ended_at = now() WHERE id = '{}'",
            key.as_uuid()
        );
        walk.prepare(end).await;
    }
    let invite = hallkeep_core::InvitesToApp {
        address: "walked@example.com".to_owned(),
        address_mark: [3; 32],
        role: None,
        link: hallkeep_core::NewLink {
            hash: [72; 32],
            letter: None,
            handed: false,
        },
    };
    let done = store.invite_to_app(&by, &invite, now).await;
    walk.did("invite_to_app", done).await;
    let done = store.give_app(&by, side.member.membership, None).await;
    walk.did("give_app", done).await;
    let done = store.take_app(&by, side.shared.membership).await;
    walk.did("take_app", done).await;
}

#[cfg(test)]
pub(crate) mod tests {
    use hallkeep_core::{
        AccessRequestId, ActingForApp, Answer, Answers, ApprovalFailure, Approvals, Decision,
        Departure, Departures, Failure, ForCustomer, Invitations, Keeps, KeyRefused, Management,
        NameParts, NewGroup, NewInvitation, NewKey, NewLink, NewMeans, NewPasskey, NewPerson,
        NotForCustomer, Opens, Organizations, Reported, Risk, Sessions, SignedInBy, Yes,
        decide_access, decide_for_customer, decide_fully_signed_in, decide_key,
    };
    use hallkeep_core::{
        AsWhoTheyAre, JobId, Letter, MailRoute, NewJob, SessionId, SignUps, Whose, Work,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use tokio::task::JoinSet;

    use super::*;
    use crate::approvals::{to_ask, waits};
    use crate::invitations::tests::{joins, person};
    use crate::manage::tests::inside;
    use crate::scope::Settings;
    use crate::testing::{Fixture, Member, Side, patient, until, until_changes_wait};

    const BROWSER: [u8; 32] = [7; 32];

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    pub fn customer(app: AppId, link: u8) -> NewCustomer {
        NewCustomer {
            id: OrganizationId::new(),
            app,
            title: "Lakeside Bakery".to_owned(),
            owner: format!("owner{link}@example.com"),
            owner_mark: Some([link; 32]),
            link: NewLink {
                hash: [link; 32],
                letter: None,
                handed: false,
            },
            their_id: None,
            had_by: None,
        }
    }

    fn by_letter(mut new: NewCustomer) -> NewCustomer {
        let id = JobId::new();
        let job = NewJob {
            id,
            whose: Whose::Organization(new.id),
            app: None,
            key: id.to_string(),
            work: Work::SendMail,
            sealed: Some(vec![1]),
        };
        let through = MailRoute::Installation;
        new.link.letter = Some(Letter { job, through });
        new
    }

    pub async fn full(store: &Store, person: PersonId, session: SessionId) -> FullySignedIn {
        let full = decide_fully_signed_in(store, person, session, now()).await;
        full.unwrap().unwrap()
    }

    /// Signs up as somebody who is signed in, and says that all they are asked about is theirs.
    pub async fn known(
        store: &Store,
        app: AppId,
        to: &SignsUpTo,
        by: &FullySignedIn,
        address: &str,
    ) -> Result<SignedUp> {
        let asked = store
            .asked_at_sign_up(by, app, to, address, BROWSER, now())
            .await?;
        let keeps = asked.map_or_else(
            |_| Keeps::default(),
            |asks| {
                let all: Vec<_> = asks.joins.opens.iter().map(Opens::key).collect();
                Keeps {
                    shown: all.iter().cloned().collect(),
                    mine: all.into_iter().collect(),
                }
            },
        );
        let who = WhoSignsUp::Known {
            browser: BROWSER,
            by,
            address,
            keeps: &keeps,
            passkey: None,
        };
        store.sign_up(&signs(app, to, who), now()).await
    }

    pub fn signs<'a>(app: AppId, to: &SignsUpTo, who: WhoSignsUp<'a>) -> SignsUp<'a> {
        SignsUp {
            app,
            to: to.clone(),
            name: "Robin Vega".to_owned(),
            parts: NameParts::default(),
            who,
            agreed: None,
        }
    }

    /// Digits that came from this address and were right, whoever has it by now.
    pub async fn shown(store: &Store, app: AppId, address: &str) -> ShownCode {
        let code = ShownCode {
            id: PersonId::new().as_uuid(),
            browser: [7; 32],
        };
        let mut tx = store.begin(System::SignIn).await.unwrap();
        let kept = sqlx::query(
            "INSERT INTO email_codes (id, browser_hash, address, purpose, sealed, app_id, shown_until,
                expires_at)
            VALUES ($1, $2, $3, 'sign_up', 'sealed', $4, now() + interval '1 hour', now() - interval '1 minute')",
        )
        .bind(code.id)
        .bind(code.browser.as_slice())
        .bind(address)
        .bind(app.as_uuid())
        .execute(tx.connection());
        kept.await.unwrap();
        tx.commit().await.unwrap();
        code
    }

    pub async fn with(store: &Store, app: AppId, to: &SignsUpTo, shown: ShownCode) -> SignedUp {
        let who = WhoSignsUp::New {
            person: PersonId::new(),
            means: None,
            shown,
            account: None,
        };
        store.sign_up(&signs(app, to, who), now()).await.unwrap()
    }

    pub async fn stranger(store: &Store, app: AppId, to: &SignsUpTo, address: &str) -> SignedUp {
        with(store, app, to, shown(store, app, address).await).await
    }

    /// Has its app take whoever signs up into this customer of it.
    async fn takes(fixture: &Fixture, customer: OrganizationId) {
        let sql = format!(
            "INSERT INTO sign_ups (organization_id, app_id, into_organization_id, on_since)
            SELECT organization_id, app_id, served_organization_id, now() FROM app_organizations
            WHERE served_organization_id = '{customer}' AND made_for_app
            ON CONFLICT (organization_id, app_id)
                DO UPDATE SET into_organization_id = excluded.into_organization_id, on_since = now(), own = false"
        );
        fixture.database.run(sql).await;
    }

    /// Has this app take whoever signs up to where they want to go.
    pub async fn opens_to(fixture: &Fixture, app: AppId, to: &SignsUpTo) {
        if let SignsUpTo::Customer(id) = to {
            return takes(fixture, *id).await;
        }
        let sql = format!(
            "INSERT INTO sign_ups (organization_id, app_id, on_since, own)
            SELECT organization_id, id, now(), true FROM apps WHERE id = '{app}'
            ON CONFLICT (organization_id, app_id) DO UPDATE SET on_since = now(), own = true"
        );
        fixture.database.run(sql).await;
    }

    pub fn another() -> SignsUpTo {
        SignsUpTo::New("Hillside Garage".to_owned())
    }

    /// All that somebody could have changed by trying.
    async fn all(fixture: &Fixture) -> String {
        let tables = [
            "organizations",
            "roles",
            "app_organizations",
            "people",
            "person_emails",
            "memberships",
            "membership_roles",
            "access",
            "invitations",
            "customers_by_sign_up",
            "jobs",
            "sessions",
            "audit_log",
        ];
        let each = tables.map(|table| {
            format!("(SELECT '{table} ' || md5(coalesce(string_agg(t::text, ' ' ORDER BY t::text), '')) FROM {table} t)")
        });
        fixture
            .database
            .value(format!("concat_ws(' ', {})", each.join(", ")))
            .await
    }

    async fn made(store: &Store, by: &Acting, app: AppId, link: u8) -> OrganizationId {
        let new = customer(app, link);
        store.make_customer(by, &new, None, now()).await.unwrap();
        new.id
    }

    /// A key that is good for these apps alone, or for all.
    pub async fn key(store: &Store, by: &Acting, role: Role, apps: Option<&[AppId]>, hash: u8) {
        let new = NewKey {
            agent: format!("agent{hash}"),
            role: Some(role),
            read_only: false,
            apps: apps.map(|apps| apps.iter().copied().map(Ref::Id).collect()),
            expires_at: now() + Duration::HOUR,
            may_end_sooner: true,
            hash: [hash; 32],
        };
        store.add_key(by, &new, None, now()).await.unwrap();
    }

    async fn at(
        store: &Store,
        key: u8,
        app: AppId,
        customer: OrganizationId,
    ) -> std::result::Result<ActingForApp, NotForCustomer> {
        decide_for_customer(store, [key; 32], app, customer, now())
            .await
            .unwrap()
    }

    async fn attempt(
        store: &Store,
        scope: impl Copy + Into<Settings>,
        sql: String,
    ) -> std::result::Result<u64, String> {
        let mut tx = store.begin(scope).await.unwrap();
        let done = tx.connection().execute(AssertSqlSafe(sql)).await;
        done.map(|done| done.rows_affected())
            .map_err(|error| error.as_database_error().unwrap().code().unwrap().into())
    }

    const REFUSED: &str = "42501";

    #[tokio::test]
    async fn a_customer_is_made_with_an_invitation_for_its_owner() {
        let fixture = Fixture::create().await;
        // While one is open, it takes that as well: see `customer_logins`.
        fixture.database.run("DELETE FROM customer_logins").await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let new = customer(a.app, 1);
        store.make_customer(&by, &new, None, now()).await.unwrap();

        let id = new.id;
        let value = async |sql: String| fixture.database.value(sql).await;
        let it = format!("FROM organizations WHERE id = '{id}'");
        assert_eq!(value(format!("SELECT title {it}")).await, new.title);
        // Nobody can tell from it who they are.
        let name = value(format!("SELECT name {it}")).await;
        let last = id.to_string().split('-').next_back().unwrap().to_owned();
        assert_eq!(name, format!("customer-{last}"));
        let rules: Rules =
            serde_json::from_str(&value(format!("SELECT rules {it}")).await).unwrap();
        assert_eq!(rules, Rules::of_new_customer());
        let open = "SELECT string_agg(app_id || ' ' || made_for_app, ',') FROM app_organizations";
        let open = value(format!("{open} WHERE served_organization_id = '{id}'")).await;
        assert_eq!(open, format!("{} true", a.app));
        let nobody = format!("SELECT count(*) FROM memberships WHERE organization_id = '{id}'");
        assert_eq!(value(nobody).await, "0");
        let log = |whose: OrganizationId| {
            format!(
                "SELECT string_agg(actor || ' ' || kind, ', ' ORDER BY id) FROM audit_log
                WHERE organization_id = '{whose}' AND kind IN ('organization_made', 'invitation_made')"
            )
        };
        assert_eq!(
            value(log(id)).await,
            "system organization_made, system invitation_made"
        );
        assert_eq!(value(log(a.organization)).await, "person organization_made");

        let robin = PersonId::new();
        let person = NewPerson {
            id: robin,
            name: "Robin Vega".to_owned(),
            parts: NameParts::default(),
            means: NewMeans::Passkey(NewPasskey {
                credential_id: vec![1],
                credential: r#"{"counter": 1}"#.to_owned(),
                name: "First".to_owned(),
            }),
        };
        let joined = store.join_as_new([1; 32], &person, now()).await;
        assert_eq!(joined.unwrap(), Accepted::Joined);
        let role = "SELECT string_agg(r.key, ',') FROM membership_roles h
            JOIN roles r ON r.id = h.role_id JOIN memberships m ON m.id = h.membership_id";
        let role = value(format!("{role} WHERE m.person_id = '{}'", robin.as_uuid())).await;
        assert_eq!(role, "owner");
    }

    /// What the app and its organization are called is read by the customer and by whoever holds an invitation to
    /// it, also once the app is closed to it, and is gone when the app is removed. The walls let no more be read.
    #[tokio::test]
    async fn a_customer_knows_whose_it_is_until_the_app_is_removed() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let new = customer(a.app, 1);
        store.make_customer(&by, &new, None, now()).await.unwrap();
        let there = Acting::operator(new.id);
        let whose = store.whose_customer(&there).await.unwrap().unwrap();
        assert_eq!(whose.owner_title, "Organization a");
        let invited = async || {
            let invited = store.invited(new.link.hash, now()).await;
            invited.unwrap().unwrap().customer_of
        };
        assert_eq!(invited().await, Some(whose.clone()));
        assert_eq!(store.whose_customer(&by).await.unwrap(), None);

        let (maker, app) = (a.organization, a.app);
        let seen = store.in_organization(new.id, |tx| async move {
            let mut tx = tx.enter(Maker(maker, app)).await?;
            let seen: String = sqlx::query_scalar(
                "SELECT concat_ws(' ', (SELECT count(*) FROM organizations), (SELECT count(*) FROM apps),
                    (SELECT count(*) FROM memberships), (SELECT count(*) FROM app_organizations),
                    (SELECT count(*) FROM roles), (SELECT count(*) FROM audit_log))",
            )
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, seen))
        });
        assert_eq!(seen.await.unwrap(), "1 1 0 0 0 0");

        let app = Ref::Id(a.app);
        store.close_app(&by, &app, new.id).await.unwrap();
        assert_eq!(store.whose_customer(&there).await, Ok(Some(whose.clone())));
        assert_eq!(invited().await, Some(whose));
        // Nobody writes another one over it.
        let (theirs, id) = (b.organization, new.id);
        let another = format!(
            "UPDATE organizations SET customer_of_organization = '{theirs}' WHERE id = '{id}'"
        );
        let mut db = fixture.database.superuser().await;
        let written = sqlx::query(AssertSqlSafe(another)).execute(&mut db).await;
        assert!(written.is_err(), "{written:?}");
        drop(db);
        fixture
            .database
            .run("DELETE FROM app_accounts; DELETE FROM saml_person_ids; DELETE FROM saml_connections; SET session_replication_role = replica; DELETE FROM app_person_ids")
            .await;
        store.remove_app(&by, &app, None).await.unwrap();
        assert_eq!(store.whose_customer(&there).await, Ok(None));
        assert_eq!(invited().await, None);
    }

    #[tokio::test]
    async fn only_whoever_manages_the_app_makes_a_customer_of_it() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let before = all(&fixture).await;
        let member = inside(store, a, &a.member).await;
        let done = store
            .make_customer(&member, &customer(a.app, 1), None, now())
            .await;
        let not_permitted = Err(Error::NotAllowed(NotAllowed::Permission));
        assert_eq!(done, not_permitted);
        let manages = |role: &Role| role.permissions().contains(&Permission::ManageApps);
        assert_eq!(Role::ALL.iter().filter(|role| manages(role)).count(), 2);
        for role in Role::ALL.into_iter().filter(|role| !manages(role)) {
            has_role(&fixture, a, role).await;
            let by = inside(store, a, &a.member).await;
            let before = all(&fixture).await;
            let done = store
                .make_customer(&by, &customer(a.app, 1), None, now())
                .await;
            assert_eq!(done, not_permitted, "{role:?}");
            assert_eq!(all(&fixture).await, before, "{role:?}");
        }
        // While the app is off, an owner would be invited to what nobody can open.
        let by = inside(store, a, &a.admin).await;
        let off = |at: &str| format!("UPDATE apps SET disabled_at = {at} WHERE id = '{}'", a.app);
        fixture.database.run(off("now()")).await;
        let turned_off = all(&fixture).await;
        let done = store
            .make_customer(&by, &customer(a.app, 1), None, now())
            .await;
        assert_eq!(done, Err(Error::Management(Failure::CustomerAppOff)));
        assert_eq!(all(&fixture).await, turned_off);
        fixture.database.run(off("NULL")).await;
        // An app of another organization is not there, whether this one has it open or not.
        let by = inside(store, a, &a.admin).await;
        fixture
            .open_app(b.app, b.organization, a.organization)
            .await;
        let opened = all(&fixture).await;
        let nowhere = customer(AppId::new(), 1);
        let nowhere = store.make_customer(&by, &nowhere, None, now()).await;
        assert!(matches!(nowhere, Err(Error::Management(_))), "{nowhere:?}");
        let theirs = store
            .make_customer(&by, &customer(b.app, 1), None, now())
            .await;
        assert_eq!(theirs, nowhere);
        assert_eq!(all(&fixture).await, opened);
        // Nor is one that is there made again.
        let there = NewCustomer {
            id: b.organization,
            ..customer(a.app, 1)
        };
        store
            .make_customer(&by, &there, None, now())
            .await
            .unwrap_err();
        assert_eq!(all(&fixture).await, opened);
        assert_ne!(before, opened);
    }

    /// Whoever could say this of an organization that is there would have a way into it.
    #[tokio::test]
    async fn nobody_says_that_an_organization_was_made_for_an_app_but_by_making_it() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let own = Settings {
            organization: Some(a.organization.as_uuid()),
            ..Settings::default()
        };
        let making = System::NewCustomer;
        let opens = |to: OrganizationId, made: bool| {
            format!(
                "INSERT INTO app_organizations (organization_id, app_id, served_organization_id, made_for_app)
                VALUES ('{}', '{}', '{to}', {made})",
                a.organization, a.app
            )
        };
        let marks = "UPDATE app_organizations SET made_for_app = true".to_owned();
        let refused = Err(REFUSED.to_owned());
        assert_eq!(
            attempt(store, own, opens(b.organization, true)).await,
            refused
        );
        assert_eq!(attempt(store, own, marks.clone()).await, refused);
        assert_eq!(
            attempt(store, making, opens(b.organization, true)).await,
            refused
        );
        assert_eq!(
            attempt(store, making, opens(b.organization, false)).await,
            refused
        );
        assert_eq!(attempt(store, making, marks).await, Ok(0));
        // Its own organization, which has the app by an ordinary opening.
        let close = format!("DELETE FROM app_organizations WHERE app_id = '{}'", a.app);
        fixture.database.run(close).await;
        assert_eq!(
            attempt(store, own, opens(a.organization, true)).await,
            refused
        );
        assert_eq!(
            attempt(store, making, opens(a.organization, true)).await,
            refused
        );

        // And the scope sees no organization that is there, nor changes one.
        for sql in [
            "SELECT FROM organizations",
            "UPDATE organizations SET title = 'Taken'",
            "DELETE FROM organizations",
            "SELECT FROM app_organizations",
        ] {
            let answer = attempt(store, making, sql.to_owned()).await;
            assert!(
                matches!(
                    answer.as_ref().map_err(String::as_str),
                    Ok(0) | Err(REFUSED)
                ),
                "{sql}: {answer:?}"
            );
        }
        // An organization that this transaction changed was not made by it.
        let mut touched = store.begin(own).await.unwrap();
        let title = "UPDATE organizations SET title = title".to_owned();
        let done = touched.connection().execute(AssertSqlSafe(title)).await;
        assert_eq!(done.unwrap().rows_affected(), 1);
        let mut touched = touched.enter(making).await.unwrap();
        let sees = "SELECT FROM organizations";
        let seen = touched.connection().execute(sees).await;
        assert_eq!(seen.unwrap().rows_affected(), 0);
        // Nor one that another made at the very same moment.
        touched.commit().await.unwrap();
        let mut making = store.begin(making).await.unwrap();
        let moment: String = sqlx::query_scalar("SELECT now()::text")
            .fetch_one(making.connection())
            .await
            .unwrap();
        let same = format!("UPDATE organizations SET created_at = '{moment}'");
        fixture.database.run(same).await;
        let seen = making.connection().execute(sees).await;
        assert_eq!(seen.unwrap().rows_affected(), 0);
    }

    #[tokio::test]
    async fn whoever_signs_up_is_a_plain_member_with_the_app() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let id = made(store, &by, a.app, 1).await;
        takes(&fixture, id).await;
        let to = SignsUpTo::Customer(id);
        let joined = SignedUp::Joined(id);
        assert_eq!(
            stranger(store, a.app, &to, "robin@example.com").await,
            joined
        );
        let someone = &b.member;
        let full = full(store, someone.person, someone.session).await;
        let done = known(store, a.app, &to, &full, "member-b@example.com").await;
        assert_eq!(done, Ok(joined));

        let value = async |sql: String| fixture.database.value(sql).await;
        let here = format!("WHERE organization_id = '{id}'");
        let count = |table: &str| format!("SELECT count(*) FROM {table} {here}");
        assert_eq!(value(count("memberships")).await, "2");
        assert_eq!(value(count("membership_roles")).await, "0");
        assert_eq!(value(count("access")).await, "2");
        let roles = format!("SELECT count(*) FROM access {here} AND role_id IS NOT NULL");
        assert_eq!(value(roles).await, "0");
        let kinds = "SELECT string_agg(DISTINCT actor || ' ' || kind, ', ') FROM audit_log";
        let kinds = format!("{kinds} {here} AND kind IN ('signed_up', 'access_given')");
        assert_eq!(value(kinds).await, "person signed_up, system access_given");
        // From here on the usual question is asked.
        let opens = decide_access(store, someone.person, a.app, None, someone.session, now());
        assert!(matches!(opens.await.unwrap(), Decision::Granted(_)));
        // Whoever signs up says nothing of it to anyone else.
        let elsewhere = "SELECT count(*) FROM audit_log WHERE kind = 'signed_up'";
        assert_eq!(value(elsewhere.to_owned()).await, "2");
    }

    /// Has the app as a customer, from before they were taken on where it is from. Afterwards nobody signs up to it.
    async fn was_a_customer(fixture: &Fixture, app: AppId, of: OrganizationId, whom: &Member) {
        let made = format!(
            "INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT gen_random_uuid(), '{of}', person_id, name, address FROM memberships
                WHERE id = '{membership}';
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), organization_id, '{app}', id FROM memberships
                WHERE organization_id = '{of}' AND person_id = '{person}'",
            membership = whom.membership,
            person = whom.person.as_uuid(),
        );
        fixture.database.run(made).await;
    }

    /// Whoever leaves the organization whose app it is, and is a customer of the app too, keeps it as that. Of any
    /// other organization of theirs nothing is said.
    #[tokio::test]
    async fn whoever_leaves_and_is_a_customer_of_an_app_is_not_said_to_be_without_it() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let id = made(store, &by, a.app, 1).await;
        takes(&fixture, id).await;
        was_a_customer(&fixture, a.app, id, &a.shared).await;
        // Another app of the organization, which they reach also as a member of the other one that it was
        // offered to and that was not made for it.
        let offered = AppId::new();
        let opened = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{offered}', organization_id, issuer_id, 'offered', 'Offered' FROM apps WHERE id = '{app}';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{a}', '{offered}', '{a}'), ('{a}', '{offered}', '{b}');
            INSERT INTO access (id, organization_id, app_id, membership_id) VALUES
                (gen_random_uuid(), '{a}', '{offered}', '{here}'),
                (gen_random_uuid(), '{b}', '{offered}', '{there}')",
            app = a.app,
            a = a.organization,
            b = b.organization,
            here = a.shared.membership,
            there = b.shared.membership,
        );
        fixture.database.run(opened).await;

        let whom = a.shared.membership;
        let kept = |report: &Departure| {
            let apps = report.apps.iter();
            let kept = apps.filter(|app| app.is_customer).map(|app| app.app.id);
            (report.apps.len(), kept.collect::<Vec<_>>())
        };
        let would = store.before_leaving(&by, whom, now()).await.unwrap();
        assert_eq!(kept(&would), (2, vec![a.app]));
        let ended = store.end_membership(&by, whom, now()).await.unwrap();
        assert_eq!(kept(&ended), (2, vec![a.app]));
        let later = async || match store.departure(&by, whom, now()).await.unwrap() {
            Reported::Of(report) => kept(&report),
            other => panic!("{other:?}"),
        };
        assert_eq!(later().await, (2, vec![a.app]));
        // A membership that they have left counts for nothing. The walls of a person hide what hangs on it too.
        let left = |at: &str| {
            format!(
                "SET session_replication_role = replica;
                UPDATE memberships SET ended_at = {at} WHERE organization_id = '{id}'"
            )
        };
        fixture.database.run(left("now()")).await;
        assert_eq!(later().await, (2, vec![]));
        fixture.database.run(left("NULL")).await;
        assert_eq!(later().await, (2, vec![a.app]));
        // It is looked up each time.
        let taken = format!("DELETE FROM access WHERE organization_id = '{id}'");
        fixture.database.run(taken).await;
        assert_eq!(later().await, (2, vec![]));
    }

    /// Another organization's app that is open here has customers of its own. Whoever is one of them is not said
    /// to be one to the organization that the app is only open to.
    #[tokio::test]
    async fn that_somebody_is_a_customer_of_anothers_app_is_not_said_where_it_is_only_open() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let by_b = inside(store, b, &b.admin).await;
        let theirs = made(store, &by_b, b.app, 1).await;
        takes(&fixture, theirs).await;
        was_a_customer(&fixture, b.app, theirs, &a.shared).await;
        fixture
            .open_app(b.app, b.organization, a.organization)
            .await;
        let given = format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{}', '{}', '{}')",
            a.organization, b.app, a.shared.membership
        );
        fixture.database.run(given).await;
        let report = store.end_membership(&by, a.shared.membership, now()).await;
        let report = report.unwrap();
        let app = report.apps.iter().find(|app| app.app.id == b.app);
        assert_eq!(app.map(|app| app.is_customer), Some(false), "{report:?}");
    }

    #[tokio::test]
    async fn nobody_signs_up_where_the_app_takes_nobody_in() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let by_b = inside(store, b, &b.admin).await;
        let theirs = made(store, &by_b, b.app, 1).await;
        let closed = made(store, &by, a.app, 2).await;
        let off = made(store, &by, a.app, 3).await;
        let not_named = made(store, &by, a.app, 4).await;
        takes(&fixture, theirs).await;
        store.close_app(&by, &Ref::Id(a.app), closed).await.unwrap();
        // Opened by an offer and a yes, and so not made for it.
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        let someone = &fixture.b.member;
        let full = full(store, someone.person, someone.session).await;
        let tries = async |app: AppId, to: SignsUpTo| {
            let before = all(&fixture).await;
            let done = stranger(store, app, &to, "robin@example.com").await;
            assert_eq!(done, SignedUp::NotOpen, "{to:?}");
            let address = "member-b@example.com";
            let asked = store
                .asked_at_sign_up(&full, app, &to, address, BROWSER, now())
                .await;
            assert_eq!(asked.unwrap().err(), Some(SignedUp::NotOpen), "{to:?}");
            let done = known(store, app, &to, &full, address).await;
            assert_eq!(done, Ok(SignedUp::NotOpen), "{to:?}");
            assert_eq!(all(&fixture).await, before, "{to:?}");
        };
        for organization in [
            a.organization,
            b.organization,
            theirs,
            closed,
            // Nobody has turned it on.
            off,
            OrganizationId::new(),
        ] {
            tries(a.app, SignsUpTo::Customer(organization)).await;
        }
        // And with it on, no other customer of the app than the one that it names.
        takes(&fixture, off).await;
        tries(a.app, SignsUpTo::Customer(not_named)).await;
        let set = async |on: &str| {
            let sql = format!(
                "UPDATE sign_ups SET on_since = {on} WHERE app_id = '{}'",
                a.app
            );
            fixture.database.run(sql).await;
        };
        set("NULL").await;
        tries(a.app, SignsUpTo::Customer(off)).await;
        set("now()").await;
        let turned_off = format!("UPDATE apps SET disabled_at = now() WHERE id = '{}'", a.app);
        fixture.database.run(turned_off).await;
        tries(a.app, SignsUpTo::Customer(off)).await;
        tries(a.app, another()).await;
        let on = format!("UPDATE apps SET disabled_at = NULL WHERE id = '{}'", a.app);
        fixture.database.run(on).await;
        let to = SignsUpTo::Customer(off);
        let joined = stranger(store, a.app, &to, "robin@example.com").await;
        assert_eq!(joined, SignedUp::Joined(off));
    }

    #[tokio::test]
    async fn whoever_stays_out_changes_nothing() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let id = made(store, &by, a.app, 1).await;
        takes(&fixture, id).await;
        let to = SignsUpTo::Customer(id);
        let (someone, address) = (&b.member, "member-b@example.com");
        let theirs = full(store, someone.person, someone.session).await;
        let shown_nothing = Keeps::default();
        let more = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{}', 'other@example.com', now())",
            someone.person.as_uuid()
        );
        fixture.database.run(more).await;
        for to in [&another(), &to] {
            opens_to(&fixture, a.app, to).await;
            let before = all(&fixture).await;
            // It is somebody's.
            let is_known = SignedUp::Not(Accepted::IsKnown);
            assert_eq!(stranger(store, a.app, to, address).await, is_known);
            // They have not said that it is theirs, or that what else opens their place is.
            let other = known(store, a.app, to, &theirs, "nobody@example.com").await;
            assert_eq!(other, Ok(SignedUp::NotTheirAddress));
            let who = WhoSignsUp::Known {
                browser: BROWSER,
                by: &theirs,
                address,
                keeps: &shown_nothing,
                passkey: None,
            };
            let unseen = store.sign_up(&signs(a.app, to, who), now()).await;
            assert_eq!(unseen, Ok(SignedUp::Not(Accepted::Unseen)));
            assert_eq!(all(&fixture).await, before, "{to:?}");
        }

        let joined = known(store, a.app, &to, &theirs, address).await;
        assert!(matches!(joined, Ok(SignedUp::Joined(_))), "{joined:?}");
        let before = all(&fixture).await;
        let again = known(store, a.app, &to, &theirs, address).await;
        assert_eq!(again, Ok(SignedUp::Not(Accepted::MemberAlready)));
        assert_eq!(all(&fixture).await, before);
        // An admin who ended somebody is not gone around.
        let ended = format!(
            "UPDATE memberships SET ended_at = now() WHERE organization_id = '{id}'
                AND person_id = '{}'",
            someone.person.as_uuid()
        );
        fixture.database.run(ended).await;
        let before = all(&fixture).await;
        let back = known(store, a.app, &to, &theirs, address).await;
        assert_eq!(back, Ok(SignedUp::HasLeft));
        assert_eq!(all(&fixture).await, before);

        // Whoever signed out meanwhile, or was disabled.
        let out = format!(
            "UPDATE sessions SET revoked_at = now() WHERE id = '{}'",
            someone.session.as_uuid()
        );
        fixture.database.run(out).await;
        opens_to(&fixture, a.app, &another()).await;
        let before = all(&fixture).await;
        let gone = known(store, a.app, &another(), &theirs, address).await;
        assert_eq!(gone, Ok(SignedUp::Not(Accepted::SignedOut)));
        assert_eq!(all(&fixture).await, before);
    }

    /// Refusal: the app gets one id for them as a member of its own organization and as a customer. So whatever an
    /// admin there has taken from them, signing up as who they are would give them back, with their old account.
    #[tokio::test]
    async fn whoever_has_a_place_where_the_app_is_from_goes_by_its_word_alone() {
        let group = "INSERT INTO groups (id, organization_id, name, title)
                VALUES (md5('readers')::uuid, '{owner}', 'readers', 'Readers');
            INSERT INTO group_members (organization_id, group_id, membership_id)
                VALUES ('{owner}', md5('readers')::uuid, '{member}');
            INSERT INTO access (id, organization_id, app_id, group_id)
                VALUES (gen_random_uuid(), '{owner}', '{app}', md5('readers')::uuid);";
        let out = "DELETE FROM group_members WHERE group_id = md5('readers')::uuid;";
        let by_name = "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{owner}', '{app}', '{member}');";
        let taken = "DELETE FROM access WHERE membership_id = '{member}';";
        let asks = "INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id,
                created_at, expires_at)
            SELECT md5('asks')::uuid, '{owner}', '{app}', id, person_id, now(), now() + interval '1 day'
            FROM memberships WHERE id = '{member}';";
        let ended = "UPDATE memberships SET ended_at = now() WHERE id = '{member}';";
        for (what, before, after) in [
            ("never had it", "", ""),
            ("taken by name", by_name, taken),
            ("taken with a group", group, out),
            ("asked, and the answer was no", asks, ""),
            ("ended", by_name, ended),
        ] {
            let fixture = Fixture::create().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            let by = inside(store, a, &a.admin).await;
            let id = made(store, &by, a.app, 1).await;
            takes(&fixture, id).await;
            let run = async |sql: &str| {
                let sql = sql
                    .replace("{owner}", &a.organization.to_string())
                    .replace("{app}", &a.app.to_string())
                    .replace("{member}", &a.member.membership.to_string());
                let sql = format!("SET session_replication_role = replica; {sql}");
                fixture.database.run(sql).await;
            };
            // They belong elsewhere as well, so they are signed in whatever becomes of that place.
            let nothing =
                "DELETE FROM access WHERE app_id = '{app}' AND organization_id = '{owner}';
                DELETE FROM access_requests WHERE membership_id = '{member}';";
            run(nothing).await;
            run(before).await;
            run(after).await;
            if before == asks {
                let id = fixture.database.value("SELECT md5('asks')::uuid").await;
                let id = AccessRequestId::from_uuid(id.parse().unwrap());
                let no = Answer::No { reason: None };
                let answered = store.answer_access_request(&by, id, &no, now()).await;
                answered.unwrap();
            }
            let member = &a.member;
            let stands = store.as_who_they_are(member.person, a.app, Some(id)).await;
            assert_eq!(stands, Ok(AsWhoTheyAre::GoesByOwner), "{what}");
            let theirs = full(store, member.person, member.session).await;
            let address = format!(
                "SELECT address FROM person_emails WHERE person_id = '{}' AND verified_at IS NOT NULL LIMIT 1",
                member.person.as_uuid()
            );
            let address = fixture.database.value(address).await;
            for to in [another(), SignsUpTo::Customer(id)] {
                opens_to(&fixture, a.app, &to).await;
                let now_there = all(&fixture).await;
                let asked = store.asked_at_sign_up(&theirs, a.app, &to, &address, BROWSER, now());
                let asked = asked.await.unwrap().err();
                assert_eq!(asked, Some(SignedUp::GoesByOwner), "{what}");
                // Past the page.
                let came = known(store, a.app, &to, &theirs, &address).await;
                assert_eq!(came, Ok(SignedUp::GoesByOwner), "{what}");
                assert_eq!(all(&fixture).await, now_there, "{what}");
            }
            // Whoever has a place elsewhere alone signs up.
            let stands = async || {
                store
                    .as_who_they_are(b.member.person, a.app, Some(id))
                    .await
            };
            assert_eq!(stands().await, Ok(AsWhoTheyAre::MaySignUp));
            let other = full(store, b.member.person, b.member.session).await;
            let to = SignsUpTo::Customer(id);
            let came = known(store, a.app, &to, &other, "member-b@example.com").await;
            assert_eq!(came, Ok(SignedUp::Joined(id)), "{what}");
            assert_eq!(stands().await, Ok(AsWhoTheyAre::BelongsThere));
            let ended = format!(
                "UPDATE memberships SET ended_at = now() WHERE person_id = '{}' AND organization_id = '{id}'",
                b.member.person.as_uuid()
            );
            run(&ended).await;
            assert_eq!(stands().await, Ok(AsWhoTheyAre::WasThere));
        }
    }

    /// Whoever was ended and belongs nowhere any more has an address that is free, and is somebody new with it.
    #[tokio::test]
    async fn whoever_was_ended_comes_back_by_no_sign_up_of_their_address() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let id = made(store, &by, a.app, 1).await;
        takes(&fixture, id).await;
        let (to, address) = (SignsUpTo::Customer(id), "robin@example.com");
        let joined = stranger(store, a.app, &to, address).await;
        assert_eq!(joined, SignedUp::Joined(id));
        let here = format!("FROM memberships WHERE organization_id = '{id}'");
        let value = async |sql: String| fixture.database.value(sql).await;
        let member = value(format!("SELECT id {here}")).await.parse().unwrap();
        // They have shown another one that is theirs too, and the organization does not write it down.
        let also = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), person_id, 'robin@example.org', now() {here}"
        );
        fixture.database.run(also).await;
        let operator = Acting::operator(id);
        let ended = store.end_membership(&operator, member, now()).await;
        ended.unwrap();

        let before = all(&fixture).await;
        for shown in [address, "Robin@Example.com", "robin@example.org"] {
            let back = stranger(store, a.app, &to, shown).await;
            assert_eq!(back, SignedUp::HasLeft, "{shown}");
        }
        assert_eq!(all(&fixture).await, before);
        // Nor does somebody else learn that they were there.
        let other = full(store, b.member.person, b.member.session).await;
        let named = async |address: &str| {
            let asked = store
                .asked_at_sign_up(&other, a.app, &to, address, BROWSER, now())
                .await;
            let done = known(store, a.app, &to, &other, address).await;
            (
                asked.unwrap().map(|asks| asks.joins.is_theirs),
                done.unwrap(),
            )
        };
        let not_theirs = (Ok(false), SignedUp::NotTheirAddress);
        assert_eq!(named(address).await, not_theirs);
        assert_eq!(named("nobody@example.com").await, not_theirs);

        // Nor by a customer of their own, which makes them somebody new.
        opens_to(&fixture, a.app, &another()).await;
        let SignedUp::Joined(own) = stranger(store, a.app, &another(), address).await else {
            panic!("they signed up for one of their own");
        };
        opens_to(&fixture, a.app, &to).await;
        let person = "SELECT person_id FROM person_emails
            WHERE address = 'robin@example.com' AND verified_at IS NOT NULL";
        let person = PersonId::from_uuid(value(person.to_owned()).await.parse().unwrap());
        let session = store.start_session(person, SignedInBy::EmailCode, [77; 32], now());
        let theirs = full(store, person, session.await.unwrap().unwrap()).await;
        let before = all(&fixture).await;
        let asked = store
            .asked_at_sign_up(&theirs, a.app, &to, address, BROWSER, now())
            .await;
        assert_eq!(asked.unwrap().err(), Some(SignedUp::HasLeft));
        let who = WhoSignsUp::Known {
            browser: BROWSER,
            by: &theirs,
            address,
            keeps: &Keeps::default(),
            passkey: None,
        };
        let back = store.sign_up(&signs(a.app, &to, who), now()).await;
        assert_eq!(back, Ok(SignedUp::HasLeft));
        assert_eq!(all(&fixture).await, before);

        // Nor once that is over too, and they are somebody new for the second time.
        let over = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() WHERE organization_id = '{own}'"
        );
        fixture.database.run(over).await;
        let back = stranger(store, a.app, &to, address).await;
        assert_eq!(back, SignedUp::HasLeft);
    }

    /// Refusal: however many sign up at one moment, whoever looks after the customer waits for one of them alone, and
    /// finds room when there is none for another who signs up.
    #[tokio::test]
    async fn many_who_sign_up_hold_up_no_admin() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let id = made(store, &by, a.app, 1).await;
        takes(&fixture, id).await;
        let signs_up = |number: usize| {
            let (store, app) = (store.clone(), a.app);
            async move {
                let address = format!("new{number}@example.com");
                let who = WhoSignsUp::New {
                    person: PersonId::new(),
                    means: None,
                    shown: shown(&store, app, &address).await,
                    account: None,
                };
                let new = signs(app, &SignsUpTo::Customer(id), who);
                store.sign_up(&new, now()).await
            }
        };
        let mut holds = fixture.database.superuser().await;
        let hold = format!("BEGIN; SELECT FROM organizations WHERE id = '{id}' FOR NO KEY UPDATE");
        holds.execute(AssertSqlSafe(hold)).await.unwrap();

        // One of them is under way, and the others fill their line.
        let mut coming: JoinSet<_> = (0..=100).map(signs_up).collect();
        let (line, changes) = (&store.signing_up, &store.turns);
        let line_is_full = async || line.changes_waiting(id.as_uuid()) == 100;
        until("the line is full", line_is_full).await;
        assert_eq!(signs_up(101).await, Err(Error::Busy));
        assert_eq!(changes.changes_waiting(id.as_uuid()), 0);
        let adds = {
            let store = store.clone();
            let group = NewGroup {
                name: "bakers".to_owned(),
                title: "Bakers".to_owned(),
                external_id: None,
            };
            async move {
                store
                    .add_group(&Acting::operator(id), &group, None, now())
                    .await
            }
        };
        let adds = tokio::spawn(adds);
        until_changes_wait(store, id, 1).await;

        holds.execute("COMMIT").await.unwrap();
        adds.await.unwrap().unwrap();
        coming.shutdown().await;
        let before = format!(
            "SELECT count(*) FROM audit_log WHERE organization_id = '{id}' AND kind = 'signed_up'
            AND at < (SELECT at FROM audit_log WHERE organization_id = '{id}' AND kind = 'group_added')"
        );
        assert_eq!(fixture.database.value(before).await, "1");
    }

    /// Refusal: an invitation that was open beside a sign-up does not bring back whoever was ended since. One that is
    /// made after that does.
    #[tokio::test]
    async fn an_invitation_from_before_brings_nobody_back() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let new = customer(a.app, 1);
        store.make_customer(&by, &new, None, now()).await.unwrap();
        takes(&fixture, new.id).await;
        let operator = Acting::operator(new.id);
        let to = SignsUpTo::Customer(new.id);
        let invitation = |link: u8| NewInvitation {
            address: "robin@example.com".to_owned(),
            name: None,
            role: Role::Member,
            groups: Vec::new(),
            link: customer(a.app, link).link,
        };
        let open = invitation(3);
        store.invite(&operator, &open, None, now()).await.unwrap();
        let joined = stranger(store, a.app, &to, &open.address).await;
        assert_eq!(joined, SignedUp::Joined(new.id));
        // Signing up takes an invitation that is open. One was left so before it did.
        let left = "SET session_replication_role = replica;
            UPDATE invitations SET used_at = NULL WHERE address = 'robin@example.com'";
        fixture.database.run(left).await;
        let here = "FROM memberships WHERE address = 'robin@example.com'";
        let member = fixture.database.value(format!("SELECT id {here}")).await;
        let ended = store.end_membership(&operator, member.parse().unwrap(), now());
        ended.await.unwrap();

        let comes = async |link: u8| {
            let new = NewPerson {
                id: PersonId::new(),
                name: "Robin Vega".to_owned(),
                parts: NameParts::default(),
                means: NewMeans::Passkey(NewPasskey {
                    credential_id: vec![link; 16],
                    credential: r#"{"counter": 1}"#.to_owned(),
                    name: "First".to_owned(),
                }),
            };
            store.join_as_new([link; 32], &new, now()).await.unwrap()
        };
        let before = all(&fixture).await;
        assert!(store.invited([3; 32], now()).await.unwrap().is_none());
        assert_eq!(comes(3).await, Accepted::LinkOver);
        assert_eq!(all(&fixture).await, before);
        store
            .invite(&operator, &invitation(2), None, now())
            .await
            .unwrap();
        assert_eq!(comes(2).await, Accepted::Joined);
    }

    #[tokio::test]
    async fn an_address_is_signed_up_with_once_however_many_try_at_once() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let there = made(store, &by, a.app, 1).await;
        takes(&fixture, there).await;
        let there = SignsUpTo::Customer(there);
        let (new, second) = (another(), second_app(&fixture, a).await);
        opens_to(&fixture, second, &new).await;
        for (round, address) in ["robin@example.com", "kim@example.com", "sam@example.com"]
            .into_iter()
            .enumerate()
        {
            let before = "SELECT count(*) FROM organizations";
            let before: usize = fixture.database.value(before).await.parse().unwrap();
            let all = tokio::join!(
                stranger(store, a.app, &there, address),
                stranger(store, second, &new, address),
                stranger(store, second, &new, address),
                stranger(store, a.app, &there, address),
            );
            let all = [all.0, all.1, all.2, all.3];
            let joined: Vec<_> = all
                .iter()
                .filter_map(|came| match came {
                    SignedUp::Joined(id) => Some(*id),
                    came => {
                        assert_eq!(*came, SignedUp::Not(Accepted::IsKnown), "{round}");
                        None
                    }
                })
                .collect();
            let [id] = joined[..] else { panic!("{all:?}") };
            // Nor is an organization left over by whoever came too late.
            let is_new = SignsUpTo::Customer(id) != there;
            let after = "SELECT count(*) FROM organizations";
            let after: usize = fixture.database.value(after).await.parse().unwrap();
            assert_eq!(after - before, usize::from(is_new));
        }
    }

    #[tokio::test]
    async fn whoever_signs_up_for_a_new_customer_owns_it() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        opens_to(&fixture, a.app, &another()).await;
        let done = stranger(store, a.app, &another(), "robin@example.com").await;
        let SignedUp::Joined(first) = done else {
            panic!("{done:?}")
        };
        let full = full(store, b.member.person, b.member.session).await;
        let done = known(store, a.app, &another(), &full, "member-b@example.com").await;
        let Ok(SignedUp::Joined(second)) = done else {
            panic!("{done:?}")
        };
        assert_ne!(first, second);
        for id in [first, second] {
            let value = async |sql: &str| {
                let sql = sql.replace("{here}", &format!("organization_id = '{id}'"));
                fixture.database.value(sql).await
            };
            let owner = "SELECT string_agg(r.key, ',') FROM membership_roles h
                JOIN roles r ON r.id = h.role_id WHERE h.{here}";
            assert_eq!(value(owner).await, "owner");
            assert_eq!(
                value("SELECT count(*) FROM memberships WHERE {here}").await,
                "1"
            );
            assert_eq!(value("SELECT count(*) FROM access WHERE {here}").await, "1");
            let made = format!(
                "SELECT count(*) FROM audit_log WHERE organization_id = '{}' AND actor = 'system'
                    AND kind = 'organization_made' AND details #>> '{{organization,id}}' = '{id}'",
                a.organization
            );
            assert_eq!(value(&made).await, "1");
        }
        // It is a customer of the app, and nobody of it belongs to the app's own organization.
        takes(&fixture, first).await;
        let into = SignsUpTo::Customer(first);
        let more = stranger(store, a.app, &into, "kim@example.com").await;
        assert_eq!(more, SignedUp::Joined(first));
        let strangers = "SELECT count(*) FROM memberships m JOIN memberships o
            ON o.person_id = m.person_id AND o.organization_id = '{a}' WHERE m.organization_id = '{c}'";
        let strangers = strangers
            .replace("{a}", &a.organization.to_string())
            .replace("{c}", &first.to_string());
        assert_eq!(fixture.database.value(strangers).await, "0");
    }

    /// Ticket 42e: another copy of the program can turn the switch off while the key is making a customer here.
    /// The making waits for that, sees that it is off, and asks a person.
    #[tokio::test]
    async fn a_switch_that_is_turned_off_while_the_key_makes_is_seen() {
        let fixture = Fixture::create().await;
        let (store, a) = (&patient(&fixture.store), &fixture.a);
        let by = inside(store, a, &a.admin).await;
        key(store, &by, Role::Admin, Some(&[a.app]), 11).await;
        let agent = decide_key(store, [11; 32], now()).await.unwrap().unwrap();
        let switch = |on: bool| {
            let app = a.app.as_uuid();
            format!("UPDATE apps SET makes_customers = {on} WHERE id = '{app}'")
        };
        fixture.database.run(&switch(true)).await;
        let new = customer(a.app, 1);
        let made = store.make_customer(&agent, &new, None, now()).await;
        assert!(made.is_ok(), "on, the key makes it: {:?}", made.err());

        let mut holds = fixture.database.superuser().await;
        let off = format!("BEGIN; {}", switch(false));
        holds.execute(AssertSqlSafe(off)).await.unwrap();
        let makes = tokio::spawn({
            let (store, agent) = (store.clone(), agent.clone());
            let new = customer(a.app, 2);
            async move { store.make_customer(&agent, &new, None, now()).await }
        });
        let waiting = "SELECT count(*) FROM pg_stat_activity
            WHERE datname = current_database() AND wait_event_type = 'Lock'";
        let held = async || fixture.database.value(waiting).await == "1";
        until("the making waits for the switch", held).await;
        holds.execute("COMMIT").await.unwrap();
        let risks = waits(makes.await.unwrap()).risks;
        assert!(risks.contains(&Risk::OpensToOthers), "{risks:?}");
    }

    #[tokio::test]
    async fn what_was_written_to_an_address_is_kept_for_a_day() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        // The upkeep goes by the database's time, so the row does too.
        let row = format!(
            "DELETE FROM customer_letters;
            INSERT INTO customer_letters (organization_id, address_mark, at)
            VALUES ('{}', sha256('a'::bytea), now() - interval '23 hours')",
            a.organization.as_uuid()
        );
        fixture.database.run(&row).await;
        let all = "SELECT count(*) FROM customer_letters";
        store.remove_expired().await.unwrap();
        assert_eq!(fixture.database.value(all).await, "1");
        let aged = "UPDATE customer_letters SET at = now() - interval '25 hours'";
        fixture.database.run(aged).await;
        store.remove_expired().await.unwrap();
        assert_eq!(fixture.database.value(all).await, "0");
    }

    #[tokio::test]
    async fn an_apps_key_reaches_only_customers_that_were_made_for_it() {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let by_b = inside(store, b, &b.admin).await;
        let other_app = second_app(&fixture, a).await;
        let id = made(store, &by, a.app, 1).await;
        let of_other = made(store, &by, other_app, 2).await;
        let of_b = made(store, &by_b, b.app, 3).await;
        key(store, &by, Role::Admin, Some(&[a.app]), 10).await;
        key(store, &by, Role::Admin, Some(&[a.app, other_app]), 11).await;
        key(store, &by, Role::Admin, None, 12).await;
        key(store, &by, Role::Auditor, Some(&[a.app]), 13).await;
        key(store, &by_b, Role::Admin, Some(&[b.app]), 14).await;

        let acting = at(store, 10, a.app, id).await.unwrap();
        assert_eq!(
            (acting.app(), acting.owner(), acting.customer()),
            (a.app, a.organization, id)
        );
        assert!(ForCustomer::ALL.iter().all(|what| acting.may(*what)));
        let _ = at(store, 11, a.app, id).await.unwrap();
        let _ = at(store, 11, other_app, of_other).await.unwrap();
        let auditor = at(store, 13, a.app, id).await.unwrap();
        assert!(auditor.may(ForCustomer::SeeTitle) && auditor.may(ForCustomer::SeeAccess));
        assert!(!auditor.may(ForCustomer::InviteMembers));
        assert!(!auditor.may(ForCustomer::ChangeAccess));

        // Opened by an offer, or not at all, or not there: the same words for each.
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        for elsewhere in [
            a.organization,
            b.organization,
            of_other,
            of_b,
            OrganizationId::new(),
        ] {
            let answer = at(store, 10, a.app, elsewhere).await;
            assert_eq!(answer, Err(NotForCustomer::NoCustomer), "{elsewhere}");
        }
        // One that is good for everything is not the app's, whatever else is written down of it.
        let everything = "SET session_replication_role = replica;
            UPDATE keys SET only_named_apps = false WHERE hash = decode(repeat('0b', 32), 'hex')";
        fixture.database.run(everything).await;
        let answer = at(store, 11, a.app, id).await;
        assert_eq!(answer, Err(NotForCustomer::NotOfApp));
        // It is not for this app alone, or for another. That is said wherever it is tried.
        for (hash, app, customer) in [
            (12, a.app, id),
            (12, a.app, OrganizationId::new()),
            (10, other_app, of_other),
            (10, b.app, of_b),
            (14, a.app, id),
            (14, AppId::new(), id),
        ] {
            let answer = at(store, hash, app, customer).await;
            assert_eq!(answer, Err(NotForCustomer::NotOfApp), "{hash}");
        }
        assert_eq!(
            at(store, 99, a.app, id).await,
            Err(NotForCustomer::Key(KeyRefused::Unknown))
        );

        let run = async |sql: String| fixture.database.run(sql).await;
        run(format!(
            "UPDATE apps SET disabled_at = now() WHERE id = '{}'",
            a.app
        ))
        .await;
        assert_eq!(at(store, 10, a.app, id).await, Err(NotForCustomer::AppOff));
        assert_eq!(
            at(store, 10, a.app, b.organization).await,
            Err(NotForCustomer::NoCustomer)
        );
        run(format!(
            "UPDATE apps SET disabled_at = NULL WHERE id = '{}'",
            a.app
        ))
        .await;
        let _ = at(store, 10, a.app, id).await.unwrap();

        run("UPDATE keys SET ended_at = now() WHERE hash = decode(repeat('0a', 32), 'hex')".into())
            .await;
        assert_eq!(
            at(store, 10, a.app, id).await,
            Err(NotForCustomer::Key(KeyRefused::Ended))
        );
    }

    #[tokio::test]
    async fn a_customer_that_closed_the_app_is_a_customer_no_more() {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let id = made(store, &by, a.app, 1).await;
        takes(&fixture, id).await;
        key(store, &by, Role::Admin, Some(&[a.app]), 10).await;
        let _ = at(store, 10, a.app, id).await.unwrap();

        let operator = Acting::operator(id);
        store.give_up_app(&operator, a.app).await.unwrap();
        let gone = Err(NotForCustomer::NoCustomer);
        assert_eq!(at(store, 10, a.app, id).await, gone);
        let offer = store
            .offer_app(&by, &Ref::Id(a.app), id, None, now())
            .await
            .unwrap()
            .into_inner();
        store.accept_offer(&operator, offer.id).await.unwrap();
        // It has the app again, as anybody else would.
        assert_eq!(at(store, 10, a.app, id).await, gone);
        let to = SignsUpTo::Customer(id);
        let signs_up = stranger(store, a.app, &to, "robin@example.com").await;
        assert_eq!(signs_up, SignedUp::NotOpen);
    }

    #[tokio::test]
    async fn what_a_key_makes_a_customer_of_is_its_own_app() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let other_app = second_app(&fixture, a).await;
        key(store, &by, Role::Admin, Some(&[a.app]), 10).await;
        key(store, &by, Role::Admin, None, 11).await;
        let agent = async |hash: u8| {
            let by = decide_key(store, [hash; 32], now()).await;
            by.unwrap().unwrap()
        };
        let (of_app, of_all) = (agent(10).await, agent(11).await);
        // That it is for this app alone makes no difference: whoever is invited there opens the app.
        waits(
            store
                .make_customer(&of_app, &by_letter(customer(a.app, 1)), None, now())
                .await,
        );

        let before = all(&fixture).await;
        let other = store
            .make_customer(&of_app, &by_letter(customer(other_app, 2)), None, now())
            .await;
        let elsewhere = ApprovalFailure::OtherApps;
        assert_eq!(other, Err(elsewhere.into()));
        // With the link in its hands it would be the owner itself.
        let mut handed = customer(a.app, 3);
        handed.link.handed = true;
        let done = store.make_customer(&of_app, &handed, None, now()).await;
        let elsewhere = ApprovalFailure::OtherApps;
        assert_eq!(done, Err(elsewhere.into()));
        waits(store.make_customer(&of_all, &handed, None, now()).await);
        assert_eq!(all(&fixture).await, before);
    }

    /// Refusal: whoever is invited there opens the app, as after an offer. A person sees who that is, and their yes
    /// is to this customer and this owner.
    #[tokio::test]
    async fn an_agent_opens_an_app_to_strangers_only_with_a_word() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        key(store, &by, Role::Admin, None, 11).await;
        let agent = decide_key(store, [11; 32], now()).await.unwrap().unwrap();
        let app = Ref::Id(a.app);
        let offer = store.offer_app(&agent, &app, b.organization, None, now());
        let offer = waits(offer.await);
        let new = by_letter(customer(a.app, 1));
        let before = all(&fixture).await;
        let asked = waits(store.make_customer(&agent, &new, None, now()).await);
        assert_eq!(all(&fixture).await, before);
        let opens = std::collections::BTreeSet::from([Risk::OpensToOthers]);
        assert_eq!((&asked.risks, &offer.risks), (&opens, &opens));
        assert!(
            matches!(&asked.elsewhere[..], [Event::InvitationMade { address, role: Role::Owner, .. }]
                if *address == new.owner),
            "{asked:?}"
        );

        // Said no to, and asked for once more, by another id.
        let wanted = to_ask(asked.clone());
        let first = store.ask(&agent, &wanted, now()).await.unwrap();
        assert!(first.said_no_before.is_none());
        store.refuse(&by, first.id, None, now()).await.unwrap();
        for (owner, is_same) in [(1, true), (2, false)] {
            let again = by_letter(customer(a.app, owner));
            let asked = waits(store.make_customer(&agent, &again, None, now()).await);
            let asks = store.ask(&agent, &to_ask(asked), now()).await.unwrap();
            assert_eq!(asks.said_no_before.is_some(), is_same, "{owner}");
        }

        let wanted = to_ask(asked.clone());
        let asks = store.ask(&agent, &wanted, now()).await;
        let approval = asks.unwrap().id;
        let yes = || {
            store.with_yes(Yes {
                approval,
                by: by.clone(),
                seen: asked.seen.clone(),
            })
        };
        let other = NewCustomer {
            owner: "other@example.com".to_owned(),
            owner_mark: None,
            ..new.clone()
        };
        let before = all(&fixture).await;
        let done = yes().make_customer(&agent, &other, None, now()).await;
        assert!(
            matches!(
                done,
                Err(Error::Management(Failure::Approval(
                    ApprovalFailure::Changed(_)
                )))
            ),
            "{done:?}"
        );
        assert_eq!(all(&fixture).await, before);
        yes()
            .make_customer(&agent, &new, None, now())
            .await
            .unwrap();
        let there = format!("SELECT count(*) FROM organizations WHERE id = '{}'", new.id);
        assert_eq!(fixture.database.value(there).await, "1");
    }

    /// Each customer counts its own letters, so whoever makes many would write to as many people.
    #[tokio::test]
    async fn only_so_many_customers_a_day_are_written_to() {
        let fixture = Fixture::create().await;
        let (a, few) = (&fixture.a, fixture.store.with_letters_a_day(2));
        let by = inside(&few, a, &a.admin).await;
        let make = async |new: NewCustomer| few.make_customer(&by, &new, None, now()).await;
        // One that signed up by itself was not written to.
        opens_to(&fixture, a.app, &another()).await;
        let done = stranger(&few, a.app, &another(), "robin@example.com").await;
        assert!(matches!(done, SignedUp::Joined(_)));
        make(by_letter(customer(a.app, 1))).await.unwrap();
        make(by_letter(customer(a.app, 2))).await.unwrap();
        let before = all(&fixture).await;
        let third = make(by_letter(customer(a.app, 3))).await;
        let too_many = InvitationFailure::TooManyLetters(2);
        assert_eq!(third, Err(too_many.into()));
        assert_eq!(all(&fixture).await, before);
        // A link that somebody passes on themselves sends nothing.
        make(customer(a.app, 4)).await.unwrap();
    }

    async fn has_role(fixture: &Fixture, side: &Side, role: Role) {
        let member = side.member.membership;
        let sql = format!(
            "DELETE FROM membership_roles WHERE membership_id = '{member}';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT organization_id, '{member}', id FROM roles
                WHERE organization_id = '{}' AND app_id IS NULL AND key = '{}'",
            side.organization,
            role.as_str()
        );
        fixture.database.run(sql).await;
    }

    pub async fn second_app(fixture: &Fixture, side: &Side) -> AppId {
        let id = AppId::new();
        let sql = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                VALUES ('{id}', '{0}', '{1}', 'second', 'Second');
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{0}', '{id}', '{0}')",
            side.organization,
            fixture.issuer.as_uuid()
        );
        fixture.database.run(sql).await;
        id
    }

    /// Who has the app at a customer: the key of the role in it of each giving, "-" for none.
    async fn has_app(fixture: &Fixture, there: OrganizationId) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(coalesce(r.key::text, '-'), ','), '') FROM access x
            LEFT JOIN roles r ON r.id = x.role_id WHERE x.organization_id = '{there}'"
        );
        fixture.database.value(sql).await
    }

    /// Who wrote each giving down.
    async fn told_given(fixture: &Fixture, there: OrganizationId) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(actor::text, ','), '') FROM audit_log
            WHERE organization_id = '{there}' AND kind = 'access_given'"
        );
        fixture.database.value(sql).await
    }

    /// Has the invitation of a customer bring this role in the app, as one of the app's key will.
    async fn brings_role(fixture: &Fixture, there: OrganizationId, role: RoleId) {
        let role = role.as_uuid();
        let sql = format!(
            "UPDATE invitations SET gives_role = '{role}' WHERE organization_id = '{there}'"
        );
        fixture.database.run(sql).await;
    }

    #[tokio::test]
    async fn who_joins_by_the_owners_invitation_has_the_app_once() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        for (link, role, has) in [(1, None, "-"), (2, Some(a.app_role), "editor")] {
            let new = customer(a.app, link);
            store.make_customer(&by, &new, None, now()).await.unwrap();
            if let Some(role) = role {
                brings_role(&fixture, new.id, role).await;
            }
            let says = store.invited([link; 32], now()).await.unwrap().unwrap();
            let brought = says.app.map(|app| (app.of.title, app.of.owner_title));
            let title = |sql: String| fixture.database.value(sql);
            let app = title(format!("SELECT title FROM apps WHERE id = '{}'", a.app)).await;
            let owner = format!(
                "SELECT title FROM organizations WHERE id = '{}'",
                a.organization
            );
            assert_eq!(brought, Some((app, title(owner).await)));
            assert_eq!(has_app(&fixture, new.id).await, "");

            let joined = store.join_as_new([link; 32], &person(), now()).await;
            assert_eq!(joined.unwrap(), Accepted::Joined);
            assert_eq!(has_app(&fixture, new.id).await, has);
            assert_eq!(told_given(&fixture, new.id).await, "system");
        }
    }

    /// The first owner who signs up before they open the letter takes the invitation by that.
    #[tokio::test]
    async fn signing_up_with_an_invitation_that_brings_the_app_gives_it_once() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        for (link, role, has) in [(1, None, "-"), (2, Some(a.app_role), "editor")] {
            let new = customer(a.app, link);
            store.make_customer(&by, &new, None, now()).await.unwrap();
            if let Some(role) = role {
                brings_role(&fixture, new.id, role).await;
            }
            takes(&fixture, new.id).await;
            let to = SignsUpTo::Customer(new.id);
            let came = stranger(store, a.app, &to, &new.owner).await;
            assert_eq!(came, SignedUp::Joined(new.id));
            assert_eq!(has_app(&fixture, new.id).await, has);
            assert_eq!(told_given(&fixture, new.id).await, "system");
        }
    }

    /// Refusal R62: an invitation gives an app only while it is open to the organization.
    #[tokio::test]
    async fn an_app_that_was_closed_is_not_given_by_an_invitation_from_before() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let new = customer(a.app, 1);
        store.make_customer(&by, &new, None, now()).await.unwrap();
        brings_role(&fixture, new.id, a.app_role).await;
        let app = Ref::Id(a.app);
        store.close_app(&by, &app, new.id).await.unwrap();
        // Open again, as by an offer that was taken.
        fixture.open_app(a.app, a.organization, new.id).await;

        let says = store.invited([1; 32], now()).await.unwrap().unwrap();
        assert_eq!(says.app, None);
        let joined = store.join_as_new([1; 32], &person(), now()).await;
        assert_eq!(joined.unwrap(), Accepted::Joined);
        assert_eq!(has_app(&fixture, new.id).await, "");
    }

    #[tokio::test]
    async fn whoever_was_invited_joins_although_the_app_was_removed() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let new = customer(a.app, 1);
        store.make_customer(&by, &new, None, now()).await.unwrap();
        brings_role(&fixture, new.id, a.app_role).await;
        // What waits to be removed for good is none of this test's.
        fixture
            .database
            .run("DELETE FROM app_accounts; DELETE FROM saml_person_ids; DELETE FROM saml_connections; SET session_replication_role = replica; DELETE FROM app_person_ids")
            .await;
        store.remove_app(&by, &Ref::Id(a.app), None).await.unwrap();

        let joined = store.join_as_new([1; 32], &person(), now()).await;
        assert_eq!(joined.unwrap(), Accepted::Joined);
        assert_eq!(has_app(&fixture, new.id).await, "");
    }

    /// An admin's word, as their yes to a request for access is: it gives the app also to whoever is, or was, at
    /// the app's own organization, by accepting. Signing up stays refused for them: the link is the way.
    #[tokio::test]
    async fn an_invitation_brings_the_app_also_to_whoever_the_apps_organization_has_or_had() {
        for signing_up in [false, true] {
            let fixture = Fixture::create().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            let by = inside(store, a, &a.admin).await;
            let operator = Acting::operator(a.organization);
            let ended = store.end_membership(&operator, a.shared.membership, now());
            ended.await.unwrap();
            let there = [
                (a.member.person, a.member.session, "member-a@example.com"),
                (b.shared.person, b.shared.session, "shared@example.com"),
            ];
            for (link, (person, session, address)) in (1..).zip(there) {
                let mut new = customer(a.app, link);
                new.owner = address.to_owned();
                store.make_customer(&by, &new, None, now()).await.unwrap();
                let signed_in = full(store, person, session).await;
                if signing_up {
                    takes(&fixture, new.id).await;
                    let to = SignsUpTo::Customer(new.id);
                    let done = known(store, a.app, &to, &signed_in, address).await;
                    assert_eq!(done, Ok(SignedUp::GoesByOwner), "{address}");
                }
                let done = joins(store, [link; 32], &signed_in, None).await;
                assert_eq!(done, Ok(Accepted::Joined), "{address}");
                assert_eq!(has_app(&fixture, new.id).await, "-", "{address}");
            }
        }
    }

    #[tokio::test]
    async fn an_invitation_that_is_sent_again_still_brings_the_app() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let new = customer(a.app, 1);
        store.make_customer(&by, &new, None, now()).await.unwrap();
        brings_role(&fixture, new.id, a.app_role).await;
        let first = format!(
            "SELECT id FROM invitations WHERE organization_id = '{}'",
            new.id
        );
        let first = fixture.database.value(first).await.parse().unwrap();
        let again = NewLink {
            hash: [2; 32],
            letter: None,
            handed: false,
        };
        let operator = Acting::operator(new.id);
        store
            .invite_again(&operator, first, &again, now())
            .await
            .unwrap();
        let joined = store.join_as_new([2; 32], &person(), now()).await;
        assert_eq!(joined.unwrap(), Accepted::Joined);
        assert_eq!(has_app(&fixture, new.id).await, "editor");
    }

    #[tokio::test]
    async fn an_apps_own_id_stands_for_one_of_its_customers() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let theirs = inside(store, b, &b.admin).await;
        let called = |app: AppId, link: u8, id: &str| NewCustomer {
            their_id: Some(id.to_owned()),
            ..customer(app, link)
        };
        let first = called(a.app, 1, "shop-7");
        store.make_customer(&by, &first, None, now()).await.unwrap();
        let before = all(&fixture).await;
        let second = called(a.app, 2, "shop-7");
        let second = store.make_customer(&by, &second, None, now()).await;
        assert_eq!(second, Err(Error::Taken(Taken::TheirId)));
        assert_eq!(all(&fixture).await, before);
        // Another app's id for its own customer says nothing about this one.
        let other = called(b.app, 3, "shop-7");
        store
            .make_customer(&theirs, &other, None, now())
            .await
            .unwrap();

        let app = Ref::Id(a.app);
        let page = Page {
            after: None,
            limit: 50,
        };
        let found = async |their_id| {
            let found = store.customers(&by, &app, their_id, page).await.unwrap();
            let ids = found.items.into_iter().map(|one| one.organization.id);
            ids.collect::<Vec<_>>()
        };
        assert_eq!(found(Some("shop-7")).await, [first.id]);
        assert_eq!(found(Some("acct-8")).await, []);
        assert_eq!(found(None).await, [first.id]);

        // Whoever does not say which one it takes the place of takes none's.
        let other = Error::Management(Failure::TheirIdIsAnother);
        for in_place_of in [None, Some("shop-6")] {
            for to in [Some("acct-8"), None] {
                let done = store.set_their_id(&by, &app, first.id, to, in_place_of, None);
                assert_eq!(done.await, Err(other.clone()), "{in_place_of:?}");
            }
        }
        assert_eq!(found(Some("shop-7")).await, [first.id]);
        let one = store
            .set_their_id(&by, &app, first.id, Some("acct-8"), Some("shop-7"), None)
            .await;
        assert_eq!(one.unwrap().their_id.as_deref(), Some("acct-8"));
        assert_eq!(found(Some("acct-8")).await, [first.id]);
        // Sent again, it is there already.
        let again = store
            .set_their_id(&by, &app, first.id, Some("acct-8"), Some("shop-7"), None)
            .await;
        assert_eq!(again.unwrap().their_id.as_deref(), Some("acct-8"));
        let one = store.set_their_id(&by, &app, first.id, None, Some("acct-8"), None);
        assert_eq!(one.await.unwrap().their_id, None);
    }

    /// Refusal: only whoever manages the app's organization writes down what it calls a customer, and only of an
    /// organization that was made for that app and keeps it open. Nobody else reads the list.
    #[tokio::test]
    async fn an_apps_customers_are_read_and_named_by_its_organization_alone() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let theirs = inside(store, b, &b.admin).await;
        let (of_a, of_b) = (customer(a.app, 1), customer(b.app, 2));
        store.make_customer(&by, &of_a, None, now()).await.unwrap();
        store
            .make_customer(&theirs, &of_b, None, now())
            .await
            .unwrap();
        // One that the app is open to without having been made for it.
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;

        let app = Ref::Id(a.app);
        let page = Page {
            after: None,
            limit: 50,
        };
        let before = all(&fixture).await;
        let member = inside(store, a, &a.member).await;
        for (who, may) in [(&theirs, false), (&by, true)] {
            let found = store.customers(who, &app, None, page).await;
            assert_eq!(found.is_ok(), may, "{found:?}");
        }
        let missing = |thing| Error::Management(Failure::NotFound(thing));
        for not_one in [
            b.organization,
            a.organization,
            of_b.id,
            OrganizationId::new(),
        ] {
            let done = store
                .set_their_id(&by, &app, not_one, Some("x"), None, None)
                .await;
            assert_eq!(done, Err(missing(Thing::Customer)), "{not_one}");
        }
        let done = store
            .set_their_id(&theirs, &app, of_a.id, Some("x"), None, None)
            .await;
        assert_eq!(done, Err(missing(Thing::App)));
        let done = store
            .set_their_id(&member, &app, of_a.id, Some("x"), None, None)
            .await;
        assert!(matches!(done, Err(Error::NotAllowed(_))), "{done:?}");
        assert_eq!(all(&fixture).await, before);

        store.close_app(&by, &app, of_a.id).await.unwrap();
        let done = store
            .set_their_id(&by, &app, of_a.id, Some("x"), None, None)
            .await;
        assert_eq!(done, Err(missing(Thing::Customer)));
        let found = store.customers(&by, &app, None, page).await.unwrap();
        assert_eq!(found.items, []);
    }

    #[tokio::test]
    async fn the_same_request_makes_one_customer() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        let once = Once {
            key: "one".to_owned(),
            request: "make_customer".to_owned(),
        };
        let first = customer(a.app, 1);
        let done = store.make_customer(&by, &first, Some(&once), now()).await;
        assert_eq!(done.unwrap(), Made::Now(first.id));
        let before = all(&fixture).await;
        let again = customer(a.app, 2);
        let done = store.make_customer(&by, &again, Some(&once), now()).await;
        assert_eq!(done.unwrap(), Made::Before(first.id));
        assert_eq!(all(&fixture).await, before);
    }
}
