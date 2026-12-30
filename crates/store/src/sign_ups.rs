//! Open sign-up: which apps take people, what digits that came back are good for, and the switch (refusal R57).
//! Who gets in is decided in [`crate::customers`], under the lock of the organization that they go into.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::{
    Acting, AppId, AsWhoTheyAre, ByDomain, CameTo, Event, Failure, FullySignedIn, GoesInto,
    JoinsByDomain, Look, MOST_ROLES_TOLD, MaySignUp, Mention, NewCustomer, Offered, OrganizationId,
    Permission, PersonId, PlanFailure, Ref, RoleId, RolesToTake, ShownCode, SignUpFailure,
    SignUpRules, SignUpRulesChange, SignUpSet, SignUpThere, SignUps, TakesPeople, WantsInto,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::called::name_in;
use crate::customers::ByAddress;
use crate::error::Result;
use crate::invitations::Holder;
use crate::manage::{each, mention};
use crate::scope::{Anywhere, InOrganization, System, Tx};
use crate::tokens::Ended;

/// So long digits that were right say that somebody reads the mail there: whoever is new says what they are called
/// meanwhile, and whoever is known signs up as who they are.
pub(crate) const SHOWN_LASTS: Duration = Duration::HOUR;

impl SignUps for Store {
    async fn takes_people(&self, app: AppId) -> Result<Option<TakesPeople>> {
        let app = app.as_uuid();
        self.together(|store| &store.pages.sign_ups, app, Self::who_takes_people)
            .await
    }

    async fn as_who_they_are(
        &self,
        person: PersonId,
        app: AppId,
        into: Option<OrganizationId>,
    ) -> Result<AsWhoTheyAre> {
        self.system(System::FindApp, |mut tx| async move {
            let owner = "SELECT organization_id FROM apps WHERE id = $1";
            let owner = sqlx::query_scalar(owner).bind(app.as_uuid());
            let Some(owner) = owner.fetch_optional(tx.connection()).await? else {
                return Ok((tx.anywhere(), AsWhoTheyAre::MaySignUp));
            };
            let mut tx = tx.in_organization(OrganizationId::from_uuid(owner)).await?;
            if tx.place_of(person).await?.is_some() {
                return Ok((tx.anywhere(), AsWhoTheyAre::GoesByOwner));
            }
            let Some(into) = into else {
                return Ok((tx.anywhere(), AsWhoTheyAre::MaySignUp));
            };
            let mut tx = tx.in_organization(into).await?;
            let stands = match tx.place_of(person).await? {
                Some((_, None)) => AsWhoTheyAre::BelongsThere,
                Some((_, Some(_))) => AsWhoTheyAre::WasThere,
                None => AsWhoTheyAre::MaySignUp,
            };
            Ok((tx.anywhere(), stands))
        })
        .await
    }

    async fn invited_elsewhere(
        &self,
        by: &FullySignedIn,
        app: AppId,
        address: &str,
        now: OffsetDateTime,
    ) -> Result<Offered> {
        let person = by.person();
        self.as_person(person, |mut own| async move {
            if !own.counts_as_theirs(address).await? {
                return Ok((own.anywhere(), Offered::default()));
            }
            let tx = own.anywhere();
            tx.invited_to_customers(app, address, Some(person), now)
                .await
        })
        .await
    }

    async fn code_to_sign_up_was_right(
        &self,
        code: ShownCode,
        now: OffsetDateTime,
    ) -> Result<Option<CameTo>> {
        self.system(System::SignIn, |mut tx| async move {
            let shown: Option<(String, bool)> = sqlx::query_as(
                "UPDATE email_codes SET shown_until = coalesce(shown_until, $4)
                WHERE id = $1 AND browser_hash = $2 AND purpose = 'sign_up' AND used_at IS NULL
                    AND expires_at > $3
                RETURNING address::text, shown_until = $4",
            )
            .bind(code.id)
            .bind(code.browser.as_slice())
            .bind(now)
            .bind(now + SHOWN_LASTS)
            .fetch_optional(tx.connection())
            .await?;
            let Some((address, is_first)) = shown else {
                return Ok((tx, None));
            };
            let finding = tx.enter(System::FindPerson).await?;
            let (finding, holder) = finding.holder(&address).await?;
            if holder != Holder::Stays {
                return Ok((finding, Some(CameTo::SignUp { is_first })));
            }
            // As a code to sign in with: whatever takes the address back waits for this, or was before it.
            let (own, whose) = finding.whose_address(&address).await?;
            let mut tx = own.enter(System::SignIn).await?;
            sqlx::query("UPDATE email_codes SET used_at = $2 WHERE id = $1")
                .bind(code.id)
                .bind(now)
                .execute(tx.connection())
                .await?;
            let came = whose.map(|(person, version)| CameTo::SignIn(person, version));
            Ok((tx, came))
        })
        .await
    }

    async fn may_sign_up(
        &self,
        code: ShownCode,
        wants: WantsInto,
        now: OffsetDateTime,
    ) -> Result<MaySignUp> {
        self.system(System::SignIn, |mut tx| async move {
            let shown: Option<(Uuid, String)> = sqlx::query_as(
                "SELECT app_id, address::text FROM email_codes
                WHERE id = $1 AND browser_hash = $2 AND purpose = 'sign_up' AND used_at IS NULL
                    AND shown_until > $3",
            )
            .bind(code.id)
            .bind(code.browser.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some((app, address)) = shown else {
                return Ok((tx.anywhere(), MaySignUp::Over));
            };
            let mut finding = tx.enter(System::FindApp).await?;
            let mut found = finding.apps_that_take_people(&[app]).await?;
            let Some((takes, rules)) = found.remove(&app) else {
                return Ok((finding.anywhere(), MaySignUp::NotOpen));
            };
            let Some((id, _)) = takes.into.there() else {
                let tx = finding.anywhere();
                return tx.may_make_own(takes, &rules, address, wants, now).await;
            };
            let there = finding.in_organization(id).await?;
            let (there, brought) = there.brought_by(&address, None, now).await?;
            let (mut there, by_domain) = match brought {
                ByAddress::Nobody if rules.takes(&address) => {
                    there.lets_in_at(takes.app.id, &address, id, now).await?
                }
                _ => (there, Vec::new()),
            };
            let may = match brought {
                ByAddress::Nobody => uninvited(takes, &rules, address, by_domain),
                ByAddress::Invited(used) => MaySignUp::Yes {
                    address,
                    takes: Box::new(takes),
                    invited: Some(there.invited_there(&used).await?),
                    waits: false,
                    by_domain,
                },
                ByAddress::Known | ByAddress::WasThere => MaySignUp::NotWithThis,
            };
            Ok((there.anywhere(), may))
        })
        .await
    }

    async fn joins_by_domain(
        &self,
        person: PersonId,
        app: AppId,
        address: &str,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<JoinsByDomain> {
        self.system(System::FindApp, |mut tx| async move {
            let mut found = tx.apps_that_take_people(&[app.as_uuid()]).await?;
            let found = found.remove(&app.as_uuid());
            // Whatever lets them in there, the app's own domains hold.
            if !found.is_some_and(|(_, rules)| rules.takes(address)) {
                return Ok((tx.anywhere(), JoinsByDomain::Nowhere));
            }
            let mut to = Vec::new();
            for one in tx.joins_by(app, address, now).await? {
                let mut there = tx.in_organization(one.organization).await?;
                // Whoever belongs there, or did, gains nothing.
                if there.place_of(person).await?.is_none()
                    && !there.ended_with_the_mailbox(address).await?
                {
                    to.push(one);
                }
                tx = there.enter(System::FindApp).await?;
            }
            if to.is_empty() {
                return Ok((tx.anywhere(), JoinsByDomain::Nowhere));
            }
            // Which organizations these are is said to nobody who has not just read a letter at the domain.
            let mut signing_in = tx.anywhere().enter(System::SignIn).await?;
            let has_shown = signing_in.has_shown_lately(address, browser, now).await?;
            let joins = if has_shown {
                JoinsByDomain::To(to)
            } else {
                JoinsByDomain::ShowAgain
            };
            Ok((signing_in.anywhere(), joins))
        })
        .await
    }

    async fn sign_up_set(&self, by: &Acting, app: &Ref<AppId>) -> Result<SignUpSet> {
        self.read(by, |mut tx| async move {
            let app = tx.own_app(app).await?;
            tx.sign_up_set_of(app).await
        })
        .await
    }

    async fn let_people_sign_up(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        new: Option<&NewCustomer>,
        rules: &SignUpRulesChange,
        now: OffsetDateTime,
    ) -> Result<Option<SignUpSet>> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.own_app(app).await?;
            tx.goes_before_who_signs_up(app.id).await?;
            // Each change of it goes through the app's version, as those of its look do.
            tx.app_to_change(&Ref::Id(app.id), rules.version).await?;
            let is = tx.sign_up_of(app).await?;
            let rules = rules.of(&is).map_err(Failure::SignUp)?;
            if rules.own && tx.counts_for().await?.is_some() {
                return Err(Failure::SignUp(SignUpFailure::MadeBySigningUp).into());
            }
            let changes = is.rules.changes(&rules);
            if is.on_since.is_some() && changes.is_empty() {
                let (tx, is) = tx.with_who_waits(is).await?;
                return Ok((tx, Some(is)));
            }
            // Turned on again it goes on with the same organization, also after a time when each made their own.
            let into = match (&is.into, new) {
                (Some(into), _) => Some(into.id),
                _ if rules.own => None,
                (None, None) => return Ok((tx, None)),
                (None, Some(new)) => {
                    let new = NewCustomer {
                        app: is.app.id,
                        ..new.clone()
                    };
                    (tx, _) = tx.makes_customer(by, &new, self.letters_a_day, now).await?;
                    Some(new.id)
                }
            };
            sqlx::query(
                "INSERT INTO sign_ups (organization_id, app_id, into_organization_id, on_since, domains, waits, own)
                VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (organization_id, app_id)
                DO UPDATE SET into_organization_id = $3, on_since = $4, domains = $5, waits = $6, own = $7",
            )
            .bind(tx.organization())
            .bind(is.app.id.as_uuid())
            .bind(into.map(|into| into.as_uuid()))
            .bind(is.on_since.unwrap_or(now))
            .bind(rules.domains.iter().collect::<Vec<_>>())
            .bind(rules.waits)
            .bind(rules.own)
            .execute(tx.connection())
            .await?;
            let was_on = is.on_since.is_some();
            tx.count_app_change(is.app.id).await?;
            let is = tx.sign_up_of(is.app).await?;
            let app = is.app.clone();
            let event = if was_on {
                Event::SignUpChanged { app, changes }
            } else {
                Event::SignUpTurnedOn {
                    app,
                    into: is.into.clone().filter(|_| !rules.own),
                    waits: rules.waits_for_a_yes(),
                    domains: rules.domains.into_iter().collect(),
                }
            };
            tx.record(by.actor(), &event).await?;
            let (tx, is) = tx.with_who_waits(is).await?;
            Ok((tx, Some(is)))
        })
        .await
    }

    async fn let_nobody_sign_up(&self, by: &Acting, app: &Ref<AppId>) -> Result<SignUpSet> {
        self.take_away(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.own_app(app).await?;
            tx.stop_sign_up(by, &app).await?;
            let (tx, is) = tx.sign_up_set_of(app).await?;
            Ok((tx, is, Ended::no_access()))
        })
        .await
    }
}

impl Store {
    async fn who_takes_people(self, apps: Vec<Uuid>) -> Result<HashMap<Uuid, TakesPeople>> {
        let apps = &apps;
        self.system(System::FindApp, |mut tx| async move {
            let found = tx.apps_that_take_people(apps).await?.into_iter();
            Ok((tx, found.map(|(id, (takes, _))| (id, takes)).collect()))
        })
        .await
    }
}

impl Tx<System> {
    /// Only in [`System::FindApp`]. Those of these that are on, by their ids.
    async fn apps_that_take_people(
        &mut self,
        apps: &[Uuid],
    ) -> Result<HashMap<Uuid, (TakesPeople, SignUpRules)>> {
        let rows = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text, o.owner_title::text, o.served_title::text,
                s.organization_id, s.into_organization_id, s.domains, s.waits, s.own
            FROM sign_ups s
            JOIN apps a ON a.id = s.app_id AND a.disabled_at IS NULL
            LEFT JOIN app_organizations o ON o.app_id = s.app_id
                AND o.served_organization_id = s.into_organization_id AND o.made_for_app
            WHERE s.app_id = ANY($1) AND s.on_since IS NOT NULL
                AND (s.own OR o.app_id IS NOT NULL AND NOT EXISTS (SELECT FROM organization_ends e
                    WHERE e.organization_id = s.into_organization_id AND e.taken_back_at IS NULL))",
        )
        .bind(apps)
        .fetch_all(self.connection())
        .await?;
        // One where each makes their own need not be open to any organization yet that says whose it is. Where that
        // has ended there is no answer, and nobody signs up.
        let mut owners = BTreeSet::new();
        for row in &rows {
            if row.try_get("own")? {
                owners.insert(row.try_get("organization_id")?);
            }
        }
        let title =
            |id| format!("SELECT id, title::text AS title FROM organizations WHERE id = '{id}'");
        let mut titles = HashMap::<Uuid, String>::new();
        for row in self.of_each_organization(&owners, title).await? {
            titles.insert(row.try_get("id")?, name_in(&row, "title")?);
        }
        let read = |row: &PgRow| -> Result<_> {
            let rules = rules_in(row)?;
            let (owner_title, into) = if rules.own {
                let owner: Uuid = row.try_get("organization_id")?;
                let Some(title) = titles.get(&owner) else {
                    return Ok(None);
                };
                (title.clone(), GoesInto::TheirOwn)
            } else {
                let id = OrganizationId::from_uuid(row.try_get("into_organization_id")?);
                let title = name_in(row, "served_title")?;
                (
                    name_in(row, "owner_title")?,
                    GoesInto::OneForAll { id, title },
                )
            };
            let takes = TakesPeople {
                app: mention(row, ["id", "name", "title"], AppId::from_uuid)?,
                owner_title,
                into,
                is_for_some: !rules.domains.is_empty(),
                waits: rules.waits_for_a_yes(),
                look: Look::default(),
            };
            Ok(Some((takes.app.id.as_uuid(), (takes, rules))))
        };
        rows.iter()
            .filter_map(|row| read(row).transpose())
            .collect()
    }
}

impl Tx<Anywhere> {
    /// What whoever has shown the address may do, of an app where each makes their own.
    async fn may_make_own(
        self,
        takes: TakesPeople,
        rules: &SignUpRules,
        address: String,
        wants: WantsInto,
        now: OffsetDateTime,
    ) -> Result<(Self, MaySignUp)> {
        let finding = self.enter(System::FindPerson).await?;
        let (finding, holder) = finding.holder(&address).await?;
        let tx = finding.anywhere();
        if holder == Holder::Stays {
            return Ok((tx, MaySignUp::NotWithThis));
        }
        if wants == WantsInto::TheirOwn {
            return Ok((tx, uninvited(takes, rules, address, Vec::new())));
        }
        let app = takes.app.id;
        let (mut tx, offered) = tx.invited_to_customers(app, &address, None, now).await?;
        let may = match offered.chosen(wants) {
            Some(one) => MaySignUp::Yes {
                address,
                takes: Box::new(TakesPeople {
                    into: one.into(),
                    ..takes
                }),
                invited: Some(one.there.clone()),
                waits: false,
                by_domain: Vec::new(),
            },
            None => {
                let (after, mut by_domain) = match rules.takes(&address) {
                    true => tx.lets_in(app, &address, now).await?,
                    false => (tx, Vec::new()),
                };
                tx = after;
                // An invitation says more than the domain does.
                by_domain.retain(|one| offered.all.iter().all(|to| to.id != one.organization));
                // And whoever has chosen one of the domain goes on to it, whoever else invites them.
                let theirs = |one: &ByDomain| wants == WantsInto::Invited(one.organization);
                match offered.all.is_empty() || by_domain.iter().any(theirs) {
                    true => uninvited(takes, rules, address, by_domain),
                    false => MaySignUp::Choose {
                        address,
                        takes: Box::new(takes),
                        offered,
                        by_domain,
                    },
                }
            }
        };
        Ok((tx, may))
    }

    /// Those customers of the app that let somebody new with this address join by its domain, and in which nobody
    /// with the address was before.
    async fn lets_in(
        self,
        app: AppId,
        address: &str,
        now: OffsetDateTime,
    ) -> Result<(Self, Vec<ByDomain>)> {
        let mut finding = self.enter(System::FindApp).await?;
        let mut lets_in = Vec::new();
        for one in finding.joins_by(app, address, now).await? {
            let there = finding.in_organization(one.organization).await?;
            let (mut there, brought) = there.brought_by(address, None, now).await?;
            let may = match brought {
                ByAddress::Invited(_) => true,
                ByAddress::Nobody => !there.ended_with_the_mailbox(address).await?,
                ByAddress::Known | ByAddress::WasThere => false,
            };
            if may {
                lets_in.push(one);
            }
            finding = there.enter(System::FindApp).await?;
        }
        Ok((finding.anywhere(), lets_in))
    }
}

/// For whoever goes where the app has all go who are not invited.
fn uninvited(
    takes: TakesPeople,
    rules: &SignUpRules,
    address: String,
    by_domain: Vec<ByDomain>,
) -> MaySignUp {
    if !rules.takes(&address) {
        return MaySignUp::WrongDomain;
    }
    MaySignUp::Yes {
        address,
        takes: Box::new(takes),
        invited: None,
        waits: rules.waits_for_a_yes(),
        by_domain,
    }
}

impl Tx<InOrganization> {
    /// [`Tx::lets_in`], where the app takes people into one for all: `here` is that one, to which the transaction
    /// comes back.
    async fn lets_in_at(
        self,
        app: AppId,
        address: &str,
        here: OrganizationId,
        now: OffsetDateTime,
    ) -> Result<(Self, Vec<ByDomain>)> {
        let (tx, lets_in) = self.anywhere().lets_in(app, address, now).await?;
        Ok((tx.in_organization(here).await?, lets_in))
    }

    /// Whoever makes an organization of their own by signing up to this app holds this together with all others who do,
    /// until theirs is saved. What the app says of it stays so until then.
    pub(crate) async fn signs_up_to(&mut self, app: AppId) -> Result<()> {
        let hold = "SELECT pg_advisory_xact_lock_shared(hashtextextended('signs up to ' || $1::uuid::text, 0))";
        let hold = sqlx::query(hold).bind(app.as_uuid());
        hold.execute(self.connection()).await?;
        Ok(())
    }

    /// Whoever changes that waits for those who hold it, and all who come later wait behind the change. By a lock on
    /// the row they would go past it, and it would never have its turn while many sign up.
    async fn goes_before_who_signs_up(&mut self, app: AppId) -> Result<()> {
        let hold =
            "SELECT pg_advisory_xact_lock(hashtextextended('signs up to ' || $1::uuid::text, 0))";
        let hold = sqlx::query(hold).bind(app.as_uuid());
        hold.execute(self.connection()).await?;
        Ok(())
    }

    /// Nobody new signs up from then on.
    pub(crate) async fn stop_sign_up(&mut self, by: &Acting, app: &Mention<AppId>) -> Result<()> {
        self.goes_before_who_signs_up(app.id).await?;
        let off = "UPDATE sign_ups SET on_since = NULL
            WHERE organization_id = $1 AND app_id = $2 AND on_since IS NOT NULL";
        let off = sqlx::query(off)
            .bind(self.organization())
            .bind(app.id.as_uuid());
        if off.execute(self.connection()).await?.rows_affected() > 0 {
            self.count_app_change(app.id).await?;
            let event = Event::SignUpTurnedOff { app: app.clone() };
            self.record(by.actor(), &event).await?;
        }
        Ok(())
    }

    /// What a file says of it, where [`hallkeep_core::work_out`] has found that it can be so: `opens` only where there
    /// is an organization that they go into, or each makes their own. Rules that are set while it is off hold once it
    /// is on.
    pub(crate) async fn sign_up_by_file(
        &mut self,
        by: &Acting,
        app: Mention<AppId>,
        change: &SignUpRulesChange,
        opens: bool,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.goes_before_who_signs_up(app.id).await?;
        let is = self.sign_up_of(app).await?;
        let rules = change.rules(&is.rules);
        let was_on = is.on_since.is_some();
        let is_on = opens || was_on;
        let has_place = rules.own || is.into.is_some();
        if is_on && !has_place || change.lacks_word(&is.rules, was_on, is_on) {
            return Err(PlanFailure::Changed(Vec::new()).into());
        }
        // What is off because its organization has ended goes on being that, should somebody take the end back. Where
        // each is to make their own from then on it would be on by that alone, so it is off for good.
        let ends = rules.own && !is_on;
        sqlx::query(
            "INSERT INTO sign_ups (organization_id, app_id, domains, waits, on_since, own)
            VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (organization_id, app_id)
            DO UPDATE SET domains = $3, waits = $4, own = $6,
                on_since = CASE WHEN $7 THEN NULL ELSE coalesce($5, sign_ups.on_since) END",
        )
        .bind(self.organization())
        .bind(is.app.id.as_uuid())
        .bind(rules.domains.iter().collect::<Vec<_>>())
        .bind(rules.waits)
        .bind(opens.then_some(now))
        .bind(rules.own)
        .bind(ends)
        .execute(self.connection())
        .await?;
        self.count_app_change(is.app.id).await?;
        let event = if opens {
            Event::SignUpTurnedOn {
                app: is.app,
                into: is.into.filter(|_| !rules.own),
                waits: rules.waits_for_a_yes(),
                domains: rules.domains.into_iter().collect(),
            }
        } else {
            let changes = is.rules.changes(&rules);
            Event::SignUpChanged {
                app: is.app,
                changes,
            }
        };
        self.record(by.actor(), &event).await
    }

    /// Of each app of the organization for which anything of it was ever set.
    pub(crate) async fn every_sign_up(&mut self) -> Result<Vec<PgRow>> {
        let query = format!("{SIGN_UPS} AND s.app_id IS NOT NULL");
        let rows = sqlx::query(sqlx::AssertSqlSafe(query)).bind(self.organization());
        Ok(rows.fetch_all(self.connection()).await?)
    }

    /// Where the organization that they go into has ended, or is gone, it is off, and not where each makes their own. Who can sign up stays as it was set:
    /// whoever turns it on again is not to let in more people by that.
    async fn sign_up_of(&mut self, app: Mention<AppId>) -> Result<SignUpSet> {
        let query = format!("{SIGN_UPS} AND a.id = $2");
        let row = sqlx::query(sqlx::AssertSqlSafe(query))
            .bind(self.organization())
            .bind(app.id.as_uuid())
            .fetch_one(self.connection())
            .await?;
        let there = there_in(&row)?;
        let mut roles = self.roles_to_take(&[app.id]).await?;
        let roles = roles.remove(&app.id).unwrap_or_default();
        let of_into = ["served_organization_id", "served_name", "served_title"];
        let into = there
            .has_organization
            .then(|| mention(&row, of_into, OrganizationId::from_uuid));
        Ok(SignUpSet {
            app,
            on_since: if there.is_on {
                row.try_get("on_since")?
            } else {
                None
            },
            into: into.transpose()?,
            rules: there.rules,
            roles,
            waiting: 0,
            version: row.try_get("version")?,
        })
    }

    /// Of these apps those where each who signs up makes an organization of their own now, with the roles that they can
    /// give themselves there.
    pub(crate) async fn whoever_signs_up_can_take(
        &mut self,
        apps: &[AppId],
    ) -> Result<BTreeMap<AppId, RolesToTake>> {
        if apps.is_empty() {
            return Ok(BTreeMap::new());
        }
        let of: Vec<Uuid> = sqlx::query_scalar(
            "SELECT app_id FROM sign_ups
            WHERE organization_id = $1 AND app_id = ANY($2) AND own AND on_since IS NOT NULL",
        )
        .bind(self.organization())
        .bind(each(apps, |app| app.as_uuid()))
        .fetch_all(self.connection())
        .await?;
        let of: Vec<_> = of.into_iter().map(AppId::from_uuid).collect();
        self.roles_to_take(&of).await
    }

    /// The roles of each of these apps, for those that have any.
    async fn roles_to_take(&mut self, apps: &[AppId]) -> Result<BTreeMap<AppId, RolesToTake>> {
        let rows = sqlx::query(
            "SELECT * FROM (SELECT r.app_id, r.id, r.key::text AS name, r.title::text AS title,
                    row_number() OVER (PARTITION BY r.app_id ORDER BY r.id) AS place,
                    count(*) OVER (PARTITION BY r.app_id) AS of_the_app
                FROM roles r WHERE r.organization_id = $1 AND r.app_id = ANY($2)) one
            WHERE place <= $3 ORDER BY app_id, place",
        )
        .bind(self.organization())
        .bind(each(apps, |app| app.as_uuid()))
        .bind(MOST_ROLES_TOLD as i64)
        .fetch_all(self.connection())
        .await?;
        let mut all = BTreeMap::<_, RolesToTake>::new();
        for row in &rows {
            let of = all.entry(AppId::from_uuid(row.try_get("app_id")?));
            let of = of.or_default();
            of.first
                .push(mention(row, ["id", "name", "title"], RoleId::from_uuid)?);
            let has: i64 = row.try_get("of_the_app")?;
            of.more = usize::try_from(has).unwrap_or(usize::MAX) - of.first.len();
        }
        Ok(all)
    }

    /// What all roles of these apps are called, by app. A role that somebody adds or calls something else is one that
    /// nobody has read of who said yes before, also where the page has only counted it.
    pub(crate) async fn names_of_roles(
        &mut self,
        apps: impl Iterator<Item = AppId>,
    ) -> Result<Vec<(Uuid, String, String)>> {
        let apps: Vec<Uuid> = apps.map(|app| app.as_uuid()).collect();
        if apps.is_empty() {
            return Ok(Vec::new());
        }
        let all = sqlx::query_as(
            "SELECT app_id, key::text, title::text FROM roles
            WHERE organization_id = $1 AND app_id = ANY($2) ORDER BY app_id, key",
        );
        let all = all.bind(self.organization()).bind(apps);
        Ok(all.fetch_all(self.connection()).await?)
    }

    async fn sign_up_set_of(mut self, app: Mention<AppId>) -> Result<(Self, SignUpSet)> {
        let set = self.sign_up_of(app).await?;
        self.with_who_waits(set).await
    }

    /// Counts who has signed up over there and waits for a yes. Their number, and nothing else that is over there.
    async fn with_who_waits(self, set: SignUpSet) -> Result<(Self, SignUpSet)> {
        let Some(into) = &set.into else {
            return Ok((self, set));
        };
        let here = OrganizationId::from_uuid(self.organization());
        let mut tx = self;
        // What is looked at over there is no part of this change.
        let (word, watched) = (
            std::mem::take(&mut tx.word),
            std::mem::take(&mut tx.watched),
        );
        let mut there = tx.in_organization(into.id).await?;
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM memberships m JOIN access_requests r
                ON r.organization_id = $1 AND r.membership_id = m.id AND r.app_id = $2
                AND r.expires_at - now() > '0'
            WHERE m.organization_id = $1 AND m.is_stranger",
        )
        .bind(there.organization())
        .bind(set.app.id.as_uuid())
        .fetch_one(there.connection())
        .await?;
        let mut tx = there.in_organization(here).await?;
        (tx.word, tx.watched) = (word, watched);
        let waiting = waiting.unsigned_abs();
        Ok((tx, SignUpSet { waiting, ..set }))
    }
}

/// The apps of an organization, each with what is set of signing up to it, if anything is.
const SIGN_UPS: &str =
    "SELECT a.id AS app_id, a.version, s.on_since, coalesce(s.domains, '{}') AS domains,
        coalesce(s.waits, false) AS waits, coalesce(s.own, false) AS own, o.served_organization_id,
        o.served_name::text, o.served_title::text
    FROM apps a LEFT JOIN sign_ups s ON s.organization_id = a.organization_id AND s.app_id = a.id
    LEFT JOIN app_organizations o ON o.organization_id = s.organization_id
        AND o.app_id = s.app_id AND o.served_organization_id = s.into_organization_id
        AND o.made_for_app
        AND NOT EXISTS (SELECT FROM organization_ends e
            WHERE e.organization_id = s.into_organization_id AND e.taken_back_at IS NULL)
    WHERE a.organization_id = $1";

/// What a row of [`SIGN_UPS`] says.
pub(crate) fn there_in(row: &PgRow) -> Result<SignUpThere> {
    let rules = rules_in(row)?;
    let into: Option<Uuid> = row.try_get("served_organization_id")?;
    let on_since: Option<OffsetDateTime> = row.try_get("on_since")?;
    let has_organization = into.is_some();
    Ok(SignUpThere {
        is_on: on_since.is_some() && (has_organization || rules.own),
        has_organization,
        rules,
    })
}

/// The columns `domains`, `waits` and `own`.
pub(crate) fn rules_in(row: &PgRow) -> Result<SignUpRules> {
    let domains: Vec<String> = row.try_get("domains")?;
    Ok(SignUpRules {
        domains: domains.into_iter().collect(),
        waits: row.try_get("waits")?,
        own: row.try_get("own")?,
    })
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by) = (walk.store, walk.by);
    let app = Ref::Id(walk.side.app);
    let new = crate::customers::tests::customer(walk.side.app, 71);
    let as_it_is = SignUpRulesChange::default();
    let now = OffsetDateTime::now_utc();
    let done = store.let_people_sign_up(by, &app, Some(&new), &as_it_is, now);
    let done = done.await.map(drop);
    walk.did("let_people_sign_up", done).await;
    let on = format!(
        "UPDATE sign_ups SET on_since = now() WHERE app_id = '{}'",
        walk.side.app
    );
    walk.prepare(on).await;
    let done = store.let_nobody_sign_up(by, &app).await.map(drop);
    walk.did("let_nobody_sign_up", done).await;
}

#[cfg(test)]
mod tests {
    mod by_domain;
    mod own;
    mod who;

    use hallkeep_core::{
        Accepted, Acting, Approvals, CodeFor, Customers, Departures, Invitations, JobId,
        LetterToSignUp, MailedCode, Means, NewInvitation, NewJob, NotAllowed, OrganizationId,
        Organizations, Risk, Role, SignedUp, SignsUpTo, Whose, Work, Yes, decide_key,
    };
    use tokio::task::JoinSet;

    use super::*;
    use crate::approvals::{to_ask, waits};
    use crate::customers::tests::{customer, shown, stranger, with};
    use crate::error::Error;
    use crate::manage::tests::inside;
    use crate::testing::Fixture;

    const BROWSER: [u8; 32] = [7; 32];
    /// Says nothing of who can sign up.
    const AS_IT_IS: SignUpRulesChange = SignUpRulesChange {
        domains: None,
        waits: None,
        own: None,
        keeps_apart: None,
        version: None,
    };
    const ROBIN: &str = "robin@example.com";

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn operator(of: OrganizationId) -> Acting {
        Acting::operator(of)
    }

    /// An app that takes people, and where they go.
    struct Open {
        fixture: Fixture,
        into: OrganizationId,
    }

    impl Open {
        async fn create() -> Self {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let by = inside(store, a, &a.admin).await;
            let new = customer(a.app, 1);
            let app = Ref::Id(a.app);
            let set = store.let_people_sign_up(&by, &app, Some(&new), &AS_IT_IS, now());
            let into = set.await.unwrap().unwrap().into.unwrap().id;
            Self { fixture, into }
        }

        fn to(&self) -> SignsUpTo {
            SignsUpTo::Customer(self.into)
        }

        async fn run(&self, sql: &str) {
            let sql = sql
                .replace("{app}", &self.fixture.a.app.to_string())
                .replace("{into}", &self.into.to_string());
            self.fixture.database.run(sql).await;
        }

        async fn value(&self, sql: &str) -> String {
            let sql = sql
                .replace("{app}", &self.fixture.a.app.to_string())
                .replace("{into}", &self.into.to_string());
            self.fixture.database.value(sql).await
        }

        /// Who is in there, with what they are: their addresses, roles and groups.
        async fn who_is_in(&self) -> String {
            self.value(
                "SELECT coalesce(string_agg(m.address || ' ' || (m.ended_at IS NULL)
                    || coalesce((SELECT ' ' || string_agg(r.key, ',') FROM membership_roles h
                        JOIN roles r ON r.id = h.role_id WHERE h.membership_id = m.id), '')
                    || coalesce((SELECT ' ' || string_agg(g.name, ',') FROM group_members i
                        JOIN groups g ON g.id = i.group_id WHERE i.membership_id = m.id), '')
                    || ' ' || (SELECT count(*) FROM access c WHERE c.membership_id = m.id
                        AND c.app_id = '{app}'), '; ' ORDER BY m.id), '')
                FROM memberships m WHERE m.organization_id = '{into}'",
            )
            .await
        }

        /// Asks for digits, as a page does.
        async fn asks(&self, address: &str) -> ShownCode {
            let code = MailedCode {
                id: Uuid::now_v7(),
                browser: BROWSER,
                address: address.to_owned(),
                purpose: CodeFor::SignUp,
                person: None,
                app: Some(self.fixture.a.app),
                account: None,
                sealed: b"sealed".to_vec(),
            };
            let job = JobId::new();
            let job = NewJob {
                id: job,
                whose: Whose::Nobody,
                app: None,
                key: job.to_string(),
                work: Work::SendCode {
                    code: code.id,
                    signs_up: true,
                },
                sealed: None,
            };
            let store = &self.fixture.store;
            store.keep_code(&code, &job, None, now()).await.unwrap();
            let browser = BROWSER;
            ShownCode {
                id: code.id,
                browser,
            }
        }

        async fn may(&self, code: ShownCode) -> MaySignUp {
            self.fixture
                .store
                .may_sign_up(code, WantsInto::Unsaid, now())
                .await
                .unwrap()
        }

        async fn signs_up(&self, code: ShownCode) -> SignedUp {
            let store = &self.fixture.store;
            with(store, self.fixture.a.app, &self.to(), code).await
        }

        async fn right(&self, code: ShownCode) -> Option<CameTo> {
            let right = self.fixture.store.code_to_sign_up_was_right(code, now());
            right.await.unwrap()
        }
    }

    /// Refusal: where the organization that people go into has ended, the app takes nobody, as if that was never turned
    /// on, and nobody hears that it ended. Brought back, it goes on.
    #[tokio::test]
    async fn nobody_signs_up_into_one_that_has_ended() {
        let open = Open::create().await;
        let (store, a) = (&open.fixture.store, &open.fixture.a);
        let by = inside(store, a, &a.admin).await;
        let app = Ref::Id(a.app);
        let code = open.asks(ROBIN).await;
        assert_eq!(
            open.right(code).await,
            Some(CameTo::SignUp { is_first: true })
        );
        assert!(matches!(open.may(code).await, MaySignUp::Yes { .. }));

        open.run(
            "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{into}', now())",
        )
        .await;
        assert_eq!(store.takes_people(a.app).await.unwrap(), None);
        assert!(matches!(open.may(code).await, MaySignUp::NotOpen));
        assert_eq!(open.signs_up(code).await, SignedUp::NotOpen);
        let set = store.sign_up_set(&by, &app).await.unwrap();
        assert_eq!((set.on_since, set.into), (None, None));
        // Turned on again it needs another one to go into.
        let again = store
            .let_people_sign_up(&by, &app, None, &AS_IT_IS, now())
            .await;
        assert!(matches!(again, Ok(None)), "{again:?}");

        open.run("UPDATE organization_ends SET taken_back_at = now()")
            .await;
        assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));
    }

    #[tokio::test]
    async fn nobody_signs_up_without_digits_that_came_back_in_the_same_browser() {
        let open = Open::create().await;
        let code = open.asks(ROBIN).await;
        let elsewhere = ShownCode {
            browser: [8; 32],
            ..code
        };
        let nobodys = ShownCode {
            id: Uuid::now_v7(),
            ..code
        };
        // Before they were right.
        assert_eq!(open.may(code).await, MaySignUp::Over);
        assert_eq!(open.signs_up(code).await, SignedUp::NotShown);
        assert_eq!(open.right(elsewhere).await, None);
        assert_eq!(open.right(nobodys).await, None);
        assert_eq!(
            open.right(code).await,
            Some(CameTo::SignUp { is_first: true })
        );
        // They can go back and type them again.
        assert_eq!(
            open.right(code).await,
            Some(CameTo::SignUp { is_first: false })
        );
        for other in [elsewhere, nobodys] {
            assert_eq!(open.may(other).await, MaySignUp::Over);
            assert_eq!(open.signs_up(other).await, SignedUp::NotShown);
        }
        // Nor with digits that a code to sign in with was right for, those for another app, or old ones.
        let sql = "INSERT INTO email_codes (id, browser_hash, address, purpose, sealed, expires_at)
            VALUES (gen_random_uuid(), decode(repeat('07', 32), 'hex'), 'robin@example.com', 'sign_in',
                'sealed', now() + interval '10 minutes')";
        open.run(sql).await;
        let id = "SELECT id FROM email_codes WHERE purpose = 'sign_in' AND address = 'robin@example.com'";
        let to_sign_in = ShownCode {
            id: open.value(id).await.parse().unwrap(),
            ..code
        };
        assert_eq!(open.right(to_sign_in).await, None);
        let other = shown(&open.fixture.store, open.fixture.b.app, ROBIN).await;
        for code in [to_sign_in, other] {
            assert_eq!(open.signs_up(code).await, SignedUp::NotShown);
        }
        assert_eq!(open.may(other).await, MaySignUp::NotOpen);
        let old = shown(&open.fixture.store, open.fixture.a.app, ROBIN).await;
        let past = format!(
            "UPDATE email_codes SET shown_until = now() - interval '1 second' WHERE id = '{}'",
            old.id
        );
        open.run(&past).await;
        assert_eq!(open.may(old).await, MaySignUp::Over);
        assert_eq!(open.signs_up(old).await, SignedUp::NotShown);
        assert_eq!(open.right(old).await, None);
        assert_eq!(open.who_is_in().await, "");

        let yes = open.may(code).await;
        assert!(
            matches!(&yes, MaySignUp::Yes { takes, invited: None, .. } if takes.into.there().is_some_and(|(id, _)| id == open.into)),
            "{yes:?}"
        );
        assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));
        assert_eq!(open.who_is_in().await, "robin@example.com true 1");
        // Once.
        assert_eq!(open.signs_up(code).await, SignedUp::NotShown);
        assert_eq!(open.may(code).await, MaySignUp::Over);
        assert_eq!(open.right(code).await, None);
    }

    /// Whatever keeps somebody out for now leaves what they typed as it was.
    #[tokio::test]
    async fn digits_that_brought_nobody_in_are_still_good() {
        let open = Open::create().await;
        let code = shown(&open.fixture.store, open.fixture.a.app, ROBIN).await;
        let set = "UPDATE sign_ups SET on_since = {on} WHERE app_id = '{app}'";
        let off = "UPDATE apps SET disabled_at = {on} WHERE id = '{app}'";
        for (change, out, back) in [(set, "NULL", "now()"), (off, "now()", "NULL")] {
            open.run(&change.replace("{on}", out)).await;
            assert_eq!(open.may(code).await, MaySignUp::NotOpen);
            assert_eq!(open.signs_up(code).await, SignedUp::NotOpen);
            open.run(&change.replace("{on}", back)).await;
        }
        assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));

        // And once it is closed there, nobody goes in, whatever was shown before.
        let code = shown(&open.fixture.store, open.fixture.a.app, "kim@example.com").await;
        let operator = Acting::operator(open.into);
        let store = &open.fixture.store;
        store
            .give_up_app(&operator, open.fixture.a.app)
            .await
            .unwrap();
        assert_eq!(open.may(code).await, MaySignUp::NotOpen);
        assert_eq!(open.signs_up(code).await, SignedUp::NotOpen);
        assert_eq!(
            open.value(
                "SELECT coalesce(into_organization_id::text, 'nowhere') FROM sign_ups WHERE app_id = '{app}'"
            )
            .await,
            "nowhere"
        );
    }

    #[tokio::test]
    async fn of_50_who_send_the_same_digits_one_person_is_made() {
        let open = Open::create().await;
        let store = &open.fixture.store;
        let code = shown(store, open.fixture.a.app, ROBIN).await;
        let mut all = JoinSet::new();
        for _ in 0..50 {
            let (store, app, to) = (store.clone(), open.fixture.a.app, open.to());
            all.spawn(async move { with(&store, app, &to, code).await });
        }
        let came = all.join_all().await;
        let joined = SignedUp::Joined(open.into);
        assert_eq!(came.iter().filter(|came| **came == joined).count(), 1);
        let late = came.iter().filter(|came| **came != joined);
        assert!(
            late.clone().all(|came| *came == SignedUp::NotShown),
            "{came:?}"
        );
        assert_eq!(open.who_is_in().await, "robin@example.com true 1");
    }

    /// Otherwise a customer would have no owner: the first one signs up before they open the letter, is a plain
    /// member, and the invitation says that they belong there already.
    #[tokio::test]
    async fn whoever_is_invited_there_is_what_the_invitation_says() {
        let open = Open::create().await;
        let store = &open.fixture.store;
        let code = shown(store, open.fixture.a.app, "Owner1@example.com").await;
        let MaySignUp::Yes {
            invited: Some(invited),
            ..
        } = open.may(code).await
        else {
            panic!("they are invited")
        };
        assert_eq!((invited.role, invited.name), (Role::Owner, None));
        assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));
        assert_eq!(open.who_is_in().await, "Owner1@example.com true owner 1");
        // The link of the letter is over with that, and nobody belongs there twice.
        assert_eq!(store.invited([1; 32], now()).await, Ok(None));
        let left =
            "SELECT count(*) FROM invitations WHERE organization_id = '{into}' AND used_at IS NULL";
        assert_eq!(open.value(left).await, "0");
        let kinds = "SELECT string_agg(kind, ' ' ORDER BY id) FROM audit_log
            WHERE organization_id = '{into}' AND kind IN ('invitation_accepted', 'signed_up')";
        assert_eq!(open.value(kinds).await, "invitation_accepted signed_up");

        // Somebody who is invited into a group, with a name that somebody else wrote.
        let group = "INSERT INTO groups (id, organization_id, name, title)
            VALUES (gen_random_uuid(), '{into}', 'cooks', 'Cooks') RETURNING id";
        open.run(&group.replace(" RETURNING id", "")).await;
        let group = open
            .value("SELECT id FROM groups WHERE name = 'cooks'")
            .await;
        let invite = async |address: &str, link: u8| {
            let new = NewInvitation {
                address: address.to_owned(),
                name: Some("Kim Park".to_owned()),
                role: Role::Admin,
                groups: vec![Ref::Id(hallkeep_core::GroupId::from_uuid(
                    group.parse().unwrap(),
                ))],
                link: customer(open.fixture.a.app, link).link,
            };
            let operator = Acting::operator(open.into);
            store.invite(&operator, &new, None, now()).await.unwrap();
        };
        invite("kim@example.com", 2).await;
        let code = shown(store, open.fixture.a.app, "kim@example.com").await;
        let may = open.may(code).await;
        assert!(
            matches!(&may, MaySignUp::Yes { invited: Some(there), .. }
                if there.role == Role::Admin && there.name.as_deref() == Some("Kim Park")),
            "{may:?}"
        );
        open.signs_up(code).await;
        assert!(
            open.who_is_in()
                .await
                .ends_with("kim@example.com true admin cooks 1")
        );

        // One that is over counts as none, also when that was in the moment before the button.
        for (link, name, over) in [
            (3, "sam", "revoked_at = now()"),
            (4, "lee", "expires_at = now() - interval '1 second'"),
            // Whoever made it may not give this any more.
            (
                5,
                "alex",
                "made_by_membership = NULL, made_by_agent = gen_random_uuid()",
            ),
        ] {
            let address = format!("{name}@example.com");
            invite(&address, link).await;
            let code = shown(store, open.fixture.a.app, &address).await;
            assert!(matches!(
                open.may(code).await,
                MaySignUp::Yes {
                    invited: Some(_),
                    ..
                }
            ));
            let sql = format!(
                "SET session_replication_role = replica;
                UPDATE invitations SET {over} WHERE address = '{address}'"
            );
            open.run(&sql).await;
            assert!(matches!(
                open.may(code).await,
                MaySignUp::Yes { invited: None, .. }
            ));
            assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));
            let is_in = open.who_is_in().await;
            assert!(is_in.ends_with(&format!("{address} true 1")), "{is_in}");
        }
    }

    #[tokio::test]
    async fn nobody_comes_back_by_signing_up_into_a_place_that_was_ended() {
        let open = Open::create().await;
        let store = &open.fixture.store;
        let app = open.fixture.a.app;
        assert_eq!(
            stranger(store, app, &open.to(), ROBIN).await,
            SignedUp::Joined(open.into)
        );
        let operator = Acting::operator(open.into);
        let id = "SELECT id FROM memberships WHERE organization_id = '{into}'";
        let member = open.value(id).await.parse().unwrap();
        store
            .end_membership(&operator, member, now())
            .await
            .unwrap();
        let code = shown(store, app, ROBIN).await;
        assert_eq!(open.may(code).await, MaySignUp::NotWithThis);
        assert_eq!(open.signs_up(code).await, SignedUp::HasLeft);
        // Until somebody there says so.
        let again = NewInvitation {
            address: ROBIN.to_owned(),
            name: None,
            role: Role::Member,
            groups: Vec::new(),
            link: customer(app, 2).link,
        };
        store.invite(&operator, &again, None, now()).await.unwrap();
        assert!(matches!(
            open.may(code).await,
            MaySignUp::Yes {
                invited: Some(_),
                ..
            }
        ));
        assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));

        // An invitation that was there before does not count for whoever was ended after it.
        let sql = "SET session_replication_role = replica;
            INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
            SELECT gen_random_uuid(), '{into}', id, 'Kim', 'kim@example.com', now() + interval '1 second'
            FROM people WHERE id NOT IN (SELECT person_id FROM memberships WHERE organization_id = '{into}')
            LIMIT 1";
        let before = NewInvitation {
            address: "kim@example.com".to_owned(),
            link: customer(app, 3).link,
            ..again
        };
        store.invite(&operator, &before, None, now()).await.unwrap();
        open.run(sql).await;
        let code = shown(store, app, "kim@example.com").await;
        assert_eq!(open.may(code).await, MaySignUp::NotWithThis);
        assert_eq!(open.signs_up(code).await, SignedUp::HasLeft);

        // Nor beside somebody who is there with the address and never showed it.
        let sql = "SET session_replication_role = replica;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT gen_random_uuid(), '{into}', id, 'Sam', 'sam@example.com' FROM people
            WHERE id NOT IN (SELECT person_id FROM memberships WHERE organization_id = '{into}') LIMIT 1";
        open.run(sql).await;
        let code = shown(store, app, "sam@example.com").await;
        assert_eq!(open.may(code).await, MaySignUp::NotWithThis);
        assert_eq!(open.signs_up(code).await, SignedUp::HasLeft);
    }

    /// The page says the same to everybody, so the letter alone tells them apart. One goes out to each.
    #[tokio::test]
    async fn each_gets_a_letter_and_only_that_says_who_is_known() {
        let open = Open::create().await;
        let store = &open.fixture.store;
        let letter = async |address: &str| {
            let code = open.asks(address).await;
            let sent = store.code_to_send(code.id, now()).await.unwrap().unwrap();
            assert!(sent.has_somebody && sent.purpose == CodeFor::SignUp);
            let LetterToSignUp { to, is_known } = sent.signs_up.unwrap();
            assert!(!to.is_empty());
            (is_known, sent.is_taken, code)
        };
        let (is_known, has_digits, _) = letter(ROBIN).await;
        assert_eq!((is_known, has_digits), (false, true));
        let known = "member-b@example.com";
        // With a password, digits are the second thing beside it.
        open.run("DELETE FROM passwords").await;
        let takes = "UPDATE organizations SET rules = jsonb_set(rules, '{methods}', '{with}')";
        open.run(&takes.replace("{with}", r#"["passkey"]"#)).await;
        let (is_known, has_digits, _) = letter(known).await;
        assert_eq!((is_known, has_digits), (true, false));
        open.run(&takes.replace("{with}", r#"["passkey", "email_code"]"#))
            .await;
        let (is_known, has_digits, code) = letter(known).await;
        assert_eq!((is_known, has_digits), (true, true));

        // Those digits sign them in, once, and sign nobody up.
        let came = open.right(code).await;
        let person = open.fixture.b.member.person;
        assert!(
            matches!(came, Some(CameTo::SignIn(who, _)) if who == person),
            "{came:?}"
        );
        assert_eq!(open.right(code).await, None);
        assert_eq!(open.may(code).await, MaySignUp::Over);
        assert_eq!(open.signs_up(code).await, SignedUp::NotShown);

        // Somebody who belongs nowhere any more is new, and somebody disabled gets no digits.
        let disabled = "UPDATE people SET disabled_at = now() WHERE id = ";
        open.run(&format!("{disabled}'{}'", person.as_uuid())).await;
        let (is_known, has_digits, _) = letter(known).await;
        assert_eq!((is_known, has_digits), (true, false));
        let nowhere =
            "UPDATE people SET disabled_at = NULL; SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() WHERE person_id = ";
        open.run(&format!("{nowhere}'{}'", person.as_uuid())).await;
        let (is_known, has_digits, _) = letter(known).await;
        assert_eq!((is_known, has_digits), (false, true));
    }

    /// Somebody else has shown since that the address is theirs.
    #[tokio::test]
    async fn digits_from_before_somebody_took_the_address_sign_nobody_up() {
        let open = Open::create().await;
        let store = &open.fixture.store;
        let code = shown(store, open.fixture.a.app, ROBIN).await;
        let sql = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{}', '{ROBIN}', now())",
            open.fixture.b.member.person.as_uuid()
        );
        open.run(&sql).await;
        assert_eq!(open.signs_up(code).await, SignedUp::Not(Accepted::IsKnown));
        assert_eq!(open.who_is_in().await, "");
    }

    /// Whoever had the address before says that it is not theirs. Digits that somebody has typed since show whose it
    /// is now, and only those that are still on their way are over.
    #[tokio::test]
    async fn an_address_taken_back_leaves_whoever_has_shown_it_since() {
        let open = Open::create().await;
        let store = &open.fixture.store;
        let on_its_way = open.asks(ROBIN).await;
        let code = shown(store, open.fixture.a.app, ROBIN).await;
        let before = format!(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{}', '{ROBIN}', now())",
            open.fixture.b.member.person.as_uuid()
        );
        open.run(&before).await;
        let had = store.take_back_address(ROBIN, now()).await.unwrap();
        assert!(had.is_some());
        assert_eq!(open.right(on_its_way).await, None);
        assert_eq!(open.signs_up(code).await, SignedUp::Joined(open.into));
    }

    /// Nothing writes such a row. If something ever did, strangers would be in an ordinary organization, and no
    /// wall and no key of the database asks for what the app was opened: these statements alone do.
    #[tokio::test]
    async fn nobody_signs_up_into_an_organization_that_was_not_made_for_the_app() {
        let open = Open::create().await;
        let (store, a, b) = (&open.fixture.store, &open.fixture.a, &open.fixture.b);
        let by = inside(store, a, &a.admin).await;
        let code = shown(store, a.app, ROBIN).await;
        open.fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        open.run(&format!(
            "UPDATE sign_ups SET into_organization_id = '{}' WHERE app_id = '{{app}}'",
            b.organization
        ))
        .await;
        assert_eq!(store.takes_people(a.app).await, Ok(None));
        assert_eq!(open.may(code).await, MaySignUp::NotOpen);
        let set = store.sign_up_set(&by, &Ref::Id(a.app)).await.unwrap();
        assert_eq!((set.on_since, set.into), (None, None));
        // Past the page, by the name of the organization itself.
        let to = SignsUpTo::Customer(b.organization);
        assert_eq!(with(store, a.app, &to, code).await, SignedUp::NotOpen);
    }

    #[tokio::test]
    async fn whoever_manages_the_app_lets_people_sign_up_and_nobody_else() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let app = Ref::Id(a.app);
        let new = customer(a.app, 1);
        let member = inside(store, a, &a.member).await;
        let not_permitted = || Error::NotAllowed(NotAllowed::Permission);
        let set = store
            .let_people_sign_up(&member, &app, Some(&new), &AS_IT_IS, now())
            .await;
        assert_eq!(set, Err(not_permitted()));
        assert_eq!(
            store.let_nobody_sign_up(&member, &app).await,
            Err(not_permitted())
        );
        let by_b = inside(store, b, &b.admin).await;
        let set = store
            .let_people_sign_up(&by_b, &app, Some(&new), &AS_IT_IS, now())
            .await;
        assert!(matches!(set, Err(Error::Management(_))), "{set:?}");
        assert!(store.let_nobody_sign_up(&by_b, &app).await.is_err());
        assert!(store.sign_up_set(&by_b, &app).await.is_err());

        let by = inside(store, a, &a.admin).await;
        // The first time it takes somebody to own the new organization.
        assert_eq!(
            store
                .let_people_sign_up(&by, &app, None, &AS_IT_IS, now())
                .await,
            Ok(None)
        );
        assert_eq!(store.takes_people(a.app).await, Ok(None));
        let is = store.sign_up_set(&by, &app).await.unwrap();
        assert_eq!((is.on_since, is.into), (None, None));
        let on = store
            .let_people_sign_up(&by, &app, Some(&new), &AS_IT_IS, now())
            .await;
        let on = on.unwrap().unwrap();
        assert!(on.on_since.is_some());
        let into = on.into.clone().unwrap();
        assert_eq!((into.id, &into.title), (new.id, &new.title));
        let takes = store.takes_people(a.app).await.unwrap().unwrap();
        assert_eq!(takes.into.there(), Some((new.id, new.title.as_str())));
        assert_eq!(takes.app, on.app);
        // Nothing more comes of it while it is on, and it goes on with the same one.
        let organizations = "SELECT count(*) FROM organizations";
        let count = fixture.database.value(organizations).await;
        let other = customer(a.app, 2);
        let again = store.let_people_sign_up(&by, &app, Some(&other), &AS_IT_IS, now());
        assert_eq!(again.await.unwrap().unwrap().into, on.into);
        let off = store.let_nobody_sign_up(&by, &app).await.unwrap();
        assert_eq!((off.on_since, &off.into), (None, &on.into));
        assert_eq!(store.takes_people(a.app).await, Ok(None));
        store.let_nobody_sign_up(&by, &app).await.unwrap();
        let back = store
            .let_people_sign_up(&by, &app, None, &AS_IT_IS, now())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(back.into, on.into);
        assert_eq!(fixture.database.value(organizations).await, count);
        let kinds =
            "SELECT string_agg(kind, ' ' ORDER BY id) FROM audit_log WHERE kind LIKE 'sign_up_%'";
        assert_eq!(
            fixture.database.value(kinds).await,
            "sign_up_turned_on sign_up_turned_off sign_up_turned_on"
        );
    }

    /// Refusal: also where agents do everything else without a word, and it is not theirs to change that.
    #[tokio::test]
    async fn an_agent_lets_strangers_in_only_with_a_word_whatever_agents_may_do() {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        crate::customers::tests::key(store, &by, Role::Admin, None, 11).await;
        let agent = decide_key(store, [11; 32], now()).await.unwrap().unwrap();
        let app = Ref::Id(a.app);
        // As it is with an organization that is made by hand: nobody is asked here.
        store
            .make_customer(&agent, &customer(a.app, 5), None, now())
            .await
            .unwrap();
        let new = customer(a.app, 1);
        let count = async || {
            let all = "SELECT (SELECT count(*) FROM organizations) || ' '
                || (SELECT count(*) FROM sign_ups WHERE on_since IS NOT NULL)";
            fixture.database.value(all).await
        };
        let before = count().await;
        let asked = waits(
            store
                .let_people_sign_up(&agent, &app, Some(&new), &AS_IT_IS, now())
                .await,
        );
        assert!(asked.risks.contains(&Risk::OpensToOthers));
        assert_eq!(count().await, before);

        // Said no to, and asked for once more: by another id, and all the same it says so.
        let first = store.ask(&agent, &to_ask(asked.clone()), now()).await;
        let first = first.unwrap();
        assert!(first.said_no_before.is_none());
        store.refuse(&by, first.id, None, now()).await.unwrap();
        for (owner, is_same) in [(1, true), (2, false)] {
            let again = customer(a.app, owner);
            let asked = store.let_people_sign_up(&agent, &app, Some(&again), &AS_IT_IS, now());
            let asks = to_ask(waits(asked.await));
            let asks = store.ask(&agent, &asks, now()).await.unwrap();
            assert_eq!(asks.said_no_before.is_some(), is_same, "{owner}");
        }

        // Whoever says yes says it to this, and what is made then has another id. To another owner it is no yes.
        let id = store
            .ask(&agent, &to_ask(asked.clone()), now())
            .await
            .unwrap()
            .id;
        let yes = || {
            store.with_yes(Yes {
                approval: id,
                by: by.clone(),
                seen: asked.seen.clone(),
            })
        };
        let other = customer(a.app, 2);
        let done = yes()
            .let_people_sign_up(&agent, &app, Some(&other), &AS_IT_IS, now())
            .await;
        assert!(matches!(done, Err(Error::Management(_))), "{done:?}");
        assert_eq!(count().await, before);
        let again = NewCustomer {
            id: OrganizationId::new(),
            ..new.clone()
        };
        let done = yes()
            .let_people_sign_up(&agent, &app, Some(&again), &AS_IT_IS, now())
            .await;
        assert_eq!(done.unwrap().unwrap().into.unwrap().id, again.id);
        store.let_nobody_sign_up(&by, &app).await.unwrap();
        store
            .let_people_sign_up(&by, &app, Some(&new), &AS_IT_IS, now())
            .await
            .unwrap();
        // It stops strangers by itself, and asks again before they come back.
        store.let_nobody_sign_up(&agent, &app).await.unwrap();
        waits(
            store
                .let_people_sign_up(&agent, &app, None, &AS_IT_IS, now())
                .await,
        );
    }
}
